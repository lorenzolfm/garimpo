use runner::Runner as _;
use rustls_pki_types::pem::PemObject as _;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

type TestError = Box<dyn std::error::Error + Send + Sync>;

const HEADER_BYTES_MAX: usize = 64 * 1024;

const TEST_CA_PEM: &str = concat!(
    "-----BEGIN CERTIFICATE-----\n",
    "MIIBiTCCAS+gAwIBAgIUQpaTt9TtPNB1OEMp5BNFKQkzlcowCgYIKoZIzj0EAwIw\n",
    "GjEYMBYGA1UEAwwPZ2FyaW1wby10ZXN0LWNhMB4XDTI2MTIxMjE1NDc1NloXDTM2\n",
    "MTIwOTE1NDc1NlowGjEYMBYGA1UEAwwPZ2FyaW1wby10ZXN0LWNhMFkwEwYHKoZI\n",
    "zj0CAQYIKoZIzj0DAQcDQgAEDKXkDR0v9/V+91OrAgUbqpSqpA6UBZDu2yz49Va+\n",
    "0v+6EkCMQdro+vT9eco7iylo3Xsd3GAav0hXnTM21Gc8g6NTMFEwHQYDVR0OBBYE\n",
    "FLCMlJFxcYXq7qADxvPhcIFaXXpZMB8GA1UdIwQYMBaAFLCMlJFxcYXq7qADxvPh\n",
    "cIFaXXpZMA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDSAAwRQIhAJLkJv+b\n",
    "7n2PUkEs2C0la5CNwEjXxWzlUacw9jegx/NLAiAJ+FUNoA4LvXi4WRkSbmtsEcbo\n",
    "FcoNOwCtfTyGz3oCiw==\n",
    "-----END CERTIFICATE-----\n",
);

const TEST_TLS_CA_PEM: &str = concat!(
    "-----BEGIN CERTIFICATE-----\n",
    "MIIBaTCCAQ+gAwIBAgIBATAKBggqhkjOPQQDAjAbMRkwFwYDVQQDDBBnYXJpbXBv\n",
    "LWJlbmNoLWNhMCAXDTIwMDEwMTAwMDAwMFoYDzIxMjAwMTAxMDAwMDAwWjAbMRkw\n",
    "FwYDVQQDDBBnYXJpbXBvLWJlbmNoLWNhMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcD\n",
    "QgAEqOBZ0hLnVHu0vlhhhEcxwqNKkc8m4CcntgQpR2naWQV9+Tdaua9zW2T+4Q3S\n",
    "ZPwGBDuJUxnizg2VnpECsmVwUqNCMEAwDwYDVR0TAQH/BAUwAwEB/zAOBgNVHQ8B\n",
    "Af8EBAMCAQYwHQYDVR0OBBYEFJcDbbbBF1HLJ+cooFgPNj7jUe2/MAoGCCqGSM49\n",
    "BAMCA0gAMEUCIQCSiaeIKuh1tQHNFxlrF72QX6u5FRiniYZgC6aR65YAEAIgMiKE\n",
    "ryjzM1YOHOoV/TPzItVO0YOygXtELIbIQ/1TsCs=\n",
    "-----END CERTIFICATE-----\n",
);

const TEST_TLS_SERVER_CERT_PEM: &str = concat!(
    "-----BEGIN CERTIFICATE-----\n",
    "MIIBqDCCAU6gAwIBAgIBAjAKBggqhkjOPQQDAjAbMRkwFwYDVQQDDBBnYXJpbXBv\n",
    "LWJlbmNoLWNhMCAXDTIwMDEwMTAwMDAwMFoYDzIxMjAwMTAxMDAwMDAwWjAUMRIw\n",
    "EAYDVQQDDAkxMjcuMC4wLjEwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAQhNmZh\n",
    "yczEOm5/aPkKgb6q/CJ3ImOp+p9T+aBXPa2whYRizV2TTBs4uuO6B5zL32U+i+lo\n",
    "yjBPsp0jgVQCwKsfo4GHMIGEMAwGA1UdEwEB/wQCMAAwDgYDVR0PAQH/BAQDAgeA\n",
    "MBMGA1UdJQQMMAoGCCsGAQUFBwMBMA8GA1UdEQQIMAaHBH8AAAEwHQYDVR0OBBYE\n",
    "FPZi+565+MYg2KQIdoIGBzSDvwnJMB8GA1UdIwQYMBaAFJcDbbbBF1HLJ+cooFgP\n",
    "Nj7jUe2/MAoGCCqGSM49BAMCA0gAMEUCIDU45xETVjLF1MleQQUrRn+O9j2jbxMH\n",
    "HmixEfF6mADcAiEAtcGXZuyl2n0J76yw51mzyYxinhz7iv5eh4w7NN7J8aA=\n",
    "-----END CERTIFICATE-----\n",
);

const TEST_TLS_SERVER_KEY_PEM: &str = concat!(
    "-----BEGIN PRIVATE KEY-----\n",
    "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgqgU6TU1E+jpncM61\n",
    "XKZDTDLu8chY39/gmz2TfuXUReqhRANCAAQhNmZhyczEOm5/aPkKgb6q/CJ3ImOp\n",
    "+p9T+aBXPa2whYRizV2TTBs4uuO6B5zL32U+i+loyjBPsp0jgVQCwKsf\n",
    "-----END PRIVATE KEY-----\n",
);

struct RecordedRequest {
    method: String,
    path: String,
    headers: std::collections::BTreeMap<String, String>,
    body: Vec<u8>,
}

struct MockReply {
    status: u16,
    content_type: &'static str,
    body: String,
}

struct MockServerStats {
    recorded: Vec<RecordedRequest>,
    accepted_connections: usize,
}

async fn read_http_request<S>(stream: &mut S) -> Result<Option<RecordedRequest>, TestError>
where
    S: tokio::io::AsyncRead + Unpin,
{
    let mut raw = Vec::new();
    let mut byte = [0u8; 1];
    while !raw.ends_with(b"\r\n\r\n") {
        if raw.len() >= HEADER_BYTES_MAX {
            return Err("HTTP request headers exceeded limit".into());
        }
        let count = stream.read(&mut byte).await?;
        if count == 0 {
            if raw.is_empty() {
                return Ok(None);
            }
            return Err("unexpected EOF while reading HTTP request headers".into());
        }
        raw.push(byte[0]);
    }
    let header_text = String::from_utf8(raw)?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().ok_or("missing HTTP request line")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or("missing HTTP method")?.to_owned();
    let path = parts.next().ok_or("missing HTTP path")?.to_owned();

    let mut headers = std::collections::BTreeMap::new();
    let mut content_length = 0usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line.split_once(':').ok_or("malformed HTTP header")?;
        let lower = name.trim().to_ascii_lowercase();
        let trimmed = value.trim().to_owned();
        if lower == "content-length" {
            content_length = trimmed.parse()?;
        }
        headers.insert(lower, trimmed);
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        let read_bytes = stream.read_exact(&mut body).await?;
        assert_eq!(read_bytes, content_length);
    }
    Ok(Some(RecordedRequest { method, path, headers, body }))
}

fn format_http_response(reply: &MockReply, connection_header: Option<&str>) -> String {
    let reason = match reply.status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        406 => "Not Acceptable",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        _ => "Error",
    };
    let conn_line = match connection_header {
        Some(value) => format!("Connection: {value}\r\n"),
        None => String::new(),
    };
    format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{}\r\n{}",
        reply.status,
        reason,
        reply.content_type,
        reply.body.len(),
        conn_line,
        reply.body,
    )
}

async fn spawn_mock_k8s(
    replies: Vec<MockReply>,
) -> Result<
    (std::net::SocketAddr, tokio::task::JoinHandle<Result<MockServerStats, TestError>>),
    TestError,
> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let mut recorded = Vec::with_capacity(replies.len());
        let mut accepted_connections = 0_usize;
        let mut pending = std::collections::VecDeque::from(replies);

        while !pending.is_empty() {
            let (mut stream, _) = listener.accept().await?;
            accepted_connections += 1;
            while let Some(reply) = pending.pop_front() {
                let Some(req) = read_http_request(&mut stream).await? else {
                    pending.push_front(reply);
                    break;
                };
                let client_requested_close = req
                    .headers
                    .get("connection")
                    .is_some_and(|val| val.eq_ignore_ascii_case("close"));
                recorded.push(req);
                let response = format_http_response(
                    &reply,
                    if client_requested_close { Some("close") } else { None },
                );
                stream.write_all(response.as_bytes()).await?;
                stream.flush().await?;
                if client_requested_close {
                    stream.shutdown().await?;
                    break;
                }
            }
        }
        Ok(MockServerStats { recorded, accepted_connections })
    });
    Ok((addr, task))
}

const fn nonzero(value: u32) -> std::num::NonZeroU32 {
    match std::num::NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

fn sample_k8s_spec() -> runner::RunSpec {
    runner::RunSpec {
        run_id: uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_0123_4567_89ab),
        project_slug: "elo".to_owned(),
        target_name: "cbor_reader".to_owned(),
        kind: runner::RunKind::Fuzz,
        image: "ghcr.io/lorenzolfm/elo-fuzz:main".to_owned(),
        command: Vec::new(),
        args: vec!["3600".to_owned()],
        env: std::collections::BTreeMap::new(),
        commit_ref: "main".to_owned(),
        cpu_millicores: nonzero(2_000),
        memory_mib: nonzero(3_072),
        deadline_seconds: nonzero(3_600),
        data_mount_path: "/data".to_owned(),
        seed_corpus_dir: None,
        dictionary: None,
    }
}

#[tokio::test]
async fn k8s_client_drives_full_submit_poll_logs_and_cancel_lifecycle() {
    let spec = sample_k8s_spec();
    let expected_name = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-abcde", expected_name.as_str());

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "items": [] }).to_string(),
        },
        MockReply {
            status: 201,
            content_type: "application/json",
            body: serde_json::json!({ "metadata": { "name": expected_name.as_str() } }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": { "active": 1 } }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Running" } }]
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "status": {
                    "succeeded": 1,
                    "conditions": [{ "type": "Complete", "status": "True" }]
                }
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Succeeded" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "line1\nline2\n".to_owned() },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": "Success" }).to_string(),
        },
        MockReply {
            status: 404,
            content_type: "application/json",
            body: serde_json::json!({ "reason": "NotFound", "message": "already gone" })
                .to_string(),
        },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let config = runner::K8sRunnerConfig {
        namespace: "garimpo".to_owned(),
        ..runner::K8sRunnerConfig::default()
    };
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt-123".to_owned(),
        config,
    )
    .unwrap();

    let handle = client.submit(&spec).await.unwrap();
    assert_eq!(handle, expected_name);

    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Running);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Succeeded);

    let logs = client.read_logs(&handle, 6, 100).await.unwrap();
    assert_eq!(logs.text_lossy(), "line2\n");
    assert_eq!(logs.next_offset, 12);
    assert!(logs.complete);

    client.cancel(&handle).await.unwrap();
    client.cancel(&handle).await.unwrap();

    let stats = server.await.unwrap().unwrap();
    let recorded = stats.recorded;
    assert_eq!(recorded.len(), 9);
    assert_eq!(stats.accepted_connections, 1);
    for request in &recorded {
        assert_eq!(
            request.headers.get("authorization").map(String::as_str),
            Some("Bearer sa-jwt-123"),
        );
        assert_eq!(request.headers.get("connection"), None);
    }

    assert_eq!(recorded[0].method, "GET");
    assert_eq!(
        recorded[0].path,
        concat!(
            "/apis/batch/v1/namespaces/garimpo/jobs",
            "?labelSelector=app%3Dgarimpo-job%2Capp.kubernetes.io%2Fmanaged-by%3Dgarimpo",
        ),
    );
    assert_eq!(recorded[1].method, "POST");
    assert_eq!(recorded[1].path, "/apis/batch/v1/namespaces/garimpo/jobs");
    let submitted: serde_json::Value = serde_json::from_slice(&recorded[1].body).unwrap();
    assert_eq!(submitted["spec"]["backoffLimit"], 0);
    assert_eq!(submitted["spec"]["template"]["spec"]["automountServiceAccountToken"], false);
    assert_eq!(submitted["spec"]["template"]["spec"]["enableServiceLinks"], false);
    let container_security =
        &submitted["spec"]["template"]["spec"]["containers"][0]["securityContext"];
    assert_eq!(container_security["readOnlyRootFilesystem"], true);

    assert_eq!(recorded[5].method, "GET");
    assert_eq!(recorded[5].headers.get("accept").map(String::as_str), Some("application/json"));
    assert_eq!(recorded[6].method, "GET");
    assert_eq!(
        recorded[6].path,
        format!("/api/v1/namespaces/garimpo/pods/{pod_name}/log?container=runner"),
    );
    assert_eq!(recorded[6].headers.get("accept").map(String::as_str), Some("*/*"));

    assert_eq!(recorded[7].method, "DELETE");
    assert_eq!(
        recorded[7].path,
        format!(
            "/apis/batch/v1/namespaces/garimpo/jobs/{}?propagationPolicy=Background",
            expected_name.as_str(),
        ),
    );
}

#[tokio::test]
async fn k8s_client_maps_deadline_exceeded_and_pod_termination_failure() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "status": {
                    "failed": 1,
                    "conditions": [{
                        "type": "Failed",
                        "status": "True",
                        "reason": "DeadlineExceeded"
                    }]
                }
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "status": {
                    "failed": 1,
                    "conditions": [{
                        "type": "Failed",
                        "status": "True",
                        "reason": "BackoffLimitExceeded"
                    }]
                }
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{
                    "metadata": { "name": format!("{}-pod", handle.as_str()) },
                    "status": {
                        "phase": "Failed",
                        "containerStatuses": [{
                            "state": {
                                "terminated": {
                                    "exitCode": 137,
                                    "reason": "OOMKilled"
                                }
                            }
                        }]
                    }
                }]
            })
            .to_string(),
        },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::TimedOut);
    assert_eq!(
        client.poll(&handle).await.unwrap(),
        runner::JobState::Failed { exit_code: Some(137), reason: "OOMKilled".to_owned() },
    );
    let stats = server.await.unwrap().unwrap();
    assert_eq!(stats.recorded.len(), 3);
    assert_eq!(stats.accepted_connections, 1);
}

#[tokio::test]
async fn k8s_client_waits_for_the_job_verdict_before_classifying_a_failed_pod() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-pod", handle.as_str());
    let job = |status: serde_json::Value| MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({ "status": status }).to_string(),
    };
    let pods = |items: serde_json::Value| MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({ "items": items }).to_string(),
    };
    let deadline_target = serde_json::json!({
        "type": "FailureTarget",
        "status": "True",
        "reason": "DeadlineExceeded",
    });

    let replies = vec![
        job(serde_json::json!({ "terminating": 1, "conditions": [deadline_target] })),
        pods(serde_json::json!([{
            "metadata": { "name": pod_name },
            "status": { "phase": "Running" },
        }])),
        job(serde_json::json!({ "failed": 1 })),
        job(serde_json::json!({ "failed": 1, "conditions": [deadline_target] })),
        job(serde_json::json!({
            "failed": 1,
            "conditions": [
                deadline_target,
                { "type": "Failed", "status": "True", "reason": "DeadlineExceeded" },
            ],
        })),
        job(serde_json::json!({
            "failed": 1,
            "conditions": [{
                "type": "Failed",
                "status": "True",
                "reason": "BackoffLimitExceeded",
            }],
        })),
        pods(serde_json::json!([{
            "metadata": { "name": pod_name },
            "status": {
                "phase": "Failed",
                "containerStatuses": [{
                    "name": "runner",
                    "state": { "terminated": { "exitCode": 1, "reason": "Error" } },
                }],
            },
        }])),
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Running);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Pending);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::TimedOut);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::TimedOut);
    assert_eq!(
        client.poll(&handle).await.unwrap(),
        runner::JobState::Failed { exit_code: Some(1), reason: "Error".to_owned() },
    );

    let stats = server.await.unwrap().unwrap();
    assert_eq!(stats.recorded.len(), 7);
    assert_eq!(stats.accepted_connections, 1);
}

#[tokio::test]
async fn k8s_client_reports_why_a_pod_has_not_started() {
    const PULL_ERROR: &str = "failed to authorize: 401 Unauthorized";
    const NO_ROOM: &str = "0/1 nodes are available: 1 Insufficient memory.";

    let handle = runner::JobHandle::for_run(sample_k8s_spec().run_id);
    let waiting = |phase: &str, reason: &str| {
        serde_json::json!({
            "phase": phase,
            "containerStatuses": [{
                "name": "runner",
                "state": { "waiting": { "reason": reason, "message": PULL_ERROR } },
            }],
        })
    };
    let blocked = |reason: &str, message: &str| {
        runner::JobState::Blocked(runner::StartBlock::new(reason, Some(message)))
    };
    let cases = [
        (waiting("Pending", "ContainerCreating"), runner::JobState::Pending),
        (waiting("Pending", "PodInitializing"), runner::JobState::Pending),
        (waiting("Pending", "ErrImagePull"), blocked("ErrImagePull", PULL_ERROR)),
        (waiting("Pending", "ImagePullBackOff"), blocked("ImagePullBackOff", PULL_ERROR)),
        (waiting("Failed", "ImagePullBackOff"), runner::JobState::Pending),
        (
            serde_json::json!({
                "phase": "Pending",
                "conditions": [{
                    "type": "PodScheduled",
                    "status": "False",
                    "reason": "Unschedulable",
                    "message": NO_ROOM,
                }],
            }),
            blocked("Unschedulable", NO_ROOM),
        ),
        (
            serde_json::json!({
                "phase": "Pending",
                "conditions": [
                    { "type": "PodScheduled", "status": "True" },
                    { "type": "Ready", "status": "False", "reason": "ContainersNotReady" },
                ],
            }),
            runner::JobState::Pending,
        ),
    ];
    let replies = cases
        .iter()
        .flat_map(|(pod_status, _)| {
            [
                serde_json::json!({ "status": { "active": 1 } }),
                serde_json::json!({ "items": [{ "status": pod_status }] }),
            ]
        })
        .map(|body| MockReply {
            status: 200,
            content_type: "application/json",
            body: body.to_string(),
        })
        .collect();

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();
    for (pod_status, expected) in &cases {
        assert_eq!(&client.poll(&handle).await.unwrap(), expected, "{pod_status}");
    }
    server.await.unwrap().unwrap();
}

#[tokio::test]
async fn k8s_client_rejects_path_traversal_pod_name_and_propagates_pod_list_errors() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{
                    "metadata": { "name": "../../secrets/db-creds?x=" },
                    "status": { "phase": "Running" }
                }]
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": { "active": 1 } }).to_string(),
        },
        MockReply {
            status: 403,
            content_type: "application/json",
            body: serde_json::json!({
                "reason": "Forbidden",
                "message": "pods is forbidden"
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "items": [] }).to_string(),
        },
        MockReply {
            status: 201,
            content_type: "application/json",
            body: serde_json::json!({ "metadata": { "name": "different-job" } }).to_string(),
        },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    let log_err = client.read_logs(&handle, 0, 100).await.unwrap_err();
    assert!(matches!(log_err, runner::RunnerError::Parse { .. }), "{log_err:?}");

    let poll_err = client.poll(&handle).await.unwrap_err();
    assert!(
        matches!(poll_err, runner::RunnerError::KubernetesApi { status: 403, .. }),
        "{poll_err:?}",
    );

    let submit_err = client.submit(&spec).await.unwrap_err();
    assert!(matches!(submit_err, runner::RunnerError::Parse { .. }), "{submit_err:?}");

    let stats = server.await.unwrap().unwrap();
    assert_eq!(stats.recorded.len(), 5);
    assert_eq!(stats.accepted_connections, 1);
}

#[test]
fn k8s_client_loads_service_account_dir_with_ca_token_and_namespace() {
    let dir =
        std::env::temp_dir().join(format!("garimpo-sa-test-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("token"), "eyJhbGciOiJSUzI1NiJ9.payload.sig\n").unwrap();
    std::fs::write(dir.join("ca.crt"), TEST_CA_PEM).unwrap();
    std::fs::write(dir.join("namespace"), "garimpo-prod\n").unwrap();

    let client = runner::K8sClient::from_service_account_dir(
        "10.96.0.1",
        443,
        &dir,
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    assert_eq!(client.config().namespace, "garimpo-prod");
    let debug = format!("{client:?}");
    assert!(!debug.contains("eyJhbGciOiJSUzI1NiJ9"));
    assert!(debug.contains("REDACTED"));
    assert!(debug.contains("10.96.0.1:443"));
    assert!(debug.contains("tls: true"));
    assert!(client.with_request_timeout(std::time::Duration::ZERO).is_err());

    std::fs::write(dir.join("namespace"), "   \n").unwrap();
    let empty_ns = runner::K8sClient::from_service_account_dir(
        "10.96.0.1",
        443,
        &dir,
        runner::K8sRunnerConfig::default(),
    );
    assert!(empty_ns.is_err());

    std::fs::remove_file(dir.join("namespace")).unwrap();
    let fallback_config = runner::K8sRunnerConfig {
        namespace: "configured-ns".to_owned(),
        ..runner::K8sRunnerConfig::default()
    };
    let without_ns =
        runner::K8sClient::from_service_account_dir("10.96.0.1", 443, &dir, fallback_config)
            .unwrap();
    assert_eq!(without_ns.config().namespace, "configured-ns");

    std::fs::create_dir(dir.join("namespace")).unwrap();
    let dir_ns = runner::K8sClient::from_service_account_dir(
        "10.96.0.1",
        443,
        &dir,
        runner::K8sRunnerConfig::default(),
    )
    .unwrap_err();
    assert!(matches!(dir_ns, runner::RunnerError::Io { .. }), "{dir_ns:?}");

    let removed = std::fs::remove_dir_all(&dir);
    drop(removed);
}

#[tokio::test]
async fn k8s_client_poll_and_logs_handle_status_variants_and_streaming() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-pod", handle.as_str());

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "status": {
                    "conditions": [{ "type": "Complete", "status": "True" }]
                }
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": { "succeeded": 1 } }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "status": {
                    "failed": 1,
                    "conditions": [{ "type": "Failed", "status": "True" }]
                }
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "items": [] }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": { "active": 0 } }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Running" } }]
            })
            .to_string(),
        },
        MockReply {
            status: 400,
            content_type: "application/json",
            body: serde_json::json!({ "reason": "BadRequest", "message": "ContainerCreating" })
                .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Running" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "partial\n".to_owned() },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Succeeded" } }]
            })
            .to_string(),
        },
        MockReply {
            status: 400,
            content_type: "application/json",
            body: serde_json::json!({ "reason": "BadRequest", "message": "log unavailable" })
                .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Succeeded" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "abcdef".to_owned() },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Succeeded);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Succeeded);
    assert_eq!(
        client.poll(&handle).await.unwrap(),
        runner::JobState::Failed { exit_code: None, reason: "JobFailed".to_owned() },
    );
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Pending);

    let pending_logs = client.read_logs(&handle, 0, 100).await.unwrap();
    assert_eq!(pending_logs.bytes, b"");
    assert!(!pending_logs.complete);

    let running_logs = client.read_logs(&handle, 0, 100).await.unwrap();
    assert_eq!(running_logs.text_lossy(), "partial\n");
    assert_eq!(running_logs.next_offset, 8);
    assert!(!running_logs.complete);

    let terminal_bad_request = client.read_logs(&handle, 0, 100).await.unwrap_err();
    assert!(
        matches!(terminal_bad_request, runner::RunnerError::KubernetesApi { status: 400, .. }),
        "{terminal_bad_request:?}",
    );

    let sliced_logs = client.read_logs(&handle, 0, 3).await.unwrap();
    assert_eq!(sliced_logs.text_lossy(), "abc");
    assert_eq!(sliced_logs.next_offset, 3);
    assert!(!sliced_logs.complete);

    let stats = server.await.unwrap().unwrap();
    assert_eq!(stats.recorded.len(), 13);
    assert_eq!(stats.accepted_connections, 1);
}

#[tokio::test]
async fn k8s_client_reuses_single_tls_connection_across_200_active_polls() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-bench", handle.as_str());
    let poll_count = 200_usize;
    let expected_requests = poll_count * 2;

    let cert =
        rustls_pki_types::CertificateDer::from_pem_slice(TEST_TLS_SERVER_CERT_PEM.as_bytes())
            .unwrap();
    let key = rustls_pki_types::PrivateKeyDer::from_pem_slice(TEST_TLS_SERVER_KEY_PEM.as_bytes())
        .unwrap();
    #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let server_config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(server_config));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let job_reply = MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({ "status": { "active": 1 } }).to_string(),
    };
    let pod_reply = MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({
            "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Running" } }]
        })
        .to_string(),
    };
    let job_response = format_http_response(&job_reply, None);
    let pod_response = format_http_response(&pod_reply, None);

    let server = tokio::spawn(async move {
        let mut accepted_connections = 0_usize;
        let mut tls_handshakes = 0_usize;
        let mut requests_served = 0_usize;

        while requests_served < expected_requests {
            let (tcp, _) = listener.accept().await?;
            accepted_connections += 1;
            let mut tls_stream = acceptor.accept(tcp).await?;
            tls_handshakes += 1;

            while requests_served < expected_requests {
                let Some(req) = read_http_request(&mut tls_stream).await? else {
                    break;
                };
                let response = if req.path.contains("/pods?") {
                    pod_response.as_bytes()
                } else {
                    job_response.as_bytes()
                };
                tls_stream.write_all(response).await?;
                tls_stream.flush().await?;
                requests_served += 1;
            }
        }
        Ok::<(usize, usize, usize), TestError>((
            accepted_connections,
            tls_handshakes,
            requests_served,
        ))
    });

    let client = runner::K8sClient::new_https(
        "127.0.0.1",
        addr.port(),
        "sa-jwt-bench".to_owned(),
        TEST_TLS_CA_PEM.as_bytes(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    let started = std::time::Instant::now();
    for _ in 0..poll_count {
        assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Running);
    }
    let elapsed = started.elapsed();

    let (accepted_connections, tls_handshakes, requests_served) = server.await.unwrap().unwrap();
    assert_eq!(requests_served, expected_requests);
    assert_eq!(accepted_connections, 1);
    assert_eq!(tls_handshakes, 1);
    assert!(elapsed < std::time::Duration::from_secs(30), "elapsed={elapsed:?}");
}

#[tokio::test]
async fn k8s_client_recovers_from_stale_pooled_connection_on_get() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let pending_reply = MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({ "status": { "active": 0 } }).to_string(),
    };
    let succeeded_reply = MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({
            "status": {
                "succeeded": 1,
                "conditions": [{ "type": "Complete", "status": "True" }]
            }
        })
        .to_string(),
    };
    let pending_response = format_http_response(&pending_reply, None);
    let succeeded_response = format_http_response(&succeeded_reply, None);

    let server = tokio::spawn(async move {
        let mut accepted_connections = 0_usize;

        let (mut stream1, _) = listener.accept().await?;
        accepted_connections += 1;
        let first_req = read_http_request(&mut stream1).await?.ok_or("missing first request")?;
        assert_eq!(first_req.method, "GET");
        stream1.write_all(pending_response.as_bytes()).await?;
        stream1.flush().await?;

        let stale_req = read_http_request(&mut stream1).await?.ok_or("missing stale request")?;
        assert_eq!(stale_req.method, "GET");
        drop(stream1);

        let (mut stream2, _) = listener.accept().await?;
        accepted_connections += 1;
        let retry_req = read_http_request(&mut stream2).await?.ok_or("missing retry request")?;
        assert_eq!(retry_req.method, "GET");
        stream2.write_all(succeeded_response.as_bytes()).await?;
        stream2.flush().await?;

        stream2.shutdown().await?;
        drop(stream2);

        let (mut stream3, _) = listener.accept().await?;
        accepted_connections += 1;
        let third_req = read_http_request(&mut stream3).await?.ok_or("missing third request")?;
        assert_eq!(third_req.method, "GET");
        stream3.write_all(succeeded_response.as_bytes()).await?;
        stream3.flush().await?;

        Ok::<usize, TestError>(accepted_connections)
    });

    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Pending);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Succeeded);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Succeeded);

    let accepted_connections = server.await.unwrap().unwrap();
    assert_eq!(accepted_connections, 3);
}

#[tokio::test]
async fn k8s_client_respects_server_connection_close_header() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let pending_reply = MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({ "status": { "active": 0 } }).to_string(),
    };
    let close_response = format_http_response(&pending_reply, Some("close"));
    let keepalive_response = format_http_response(&pending_reply, None);

    let server = tokio::spawn(async move {
        let (mut stream1, _) = listener.accept().await?;
        let req1 = read_http_request(&mut stream1).await?.ok_or("missing first request")?;
        assert_eq!(req1.method, "GET");
        stream1.write_all(close_response.as_bytes()).await?;
        stream1.flush().await?;

        let (mut stream2, _) = listener.accept().await?;
        let req2 = read_http_request(&mut stream2).await?.ok_or("missing second request")?;
        assert_eq!(req2.method, "GET");
        stream2.write_all(keepalive_response.as_bytes()).await?;
        stream2.flush().await?;

        drop(stream1);
        Ok::<usize, TestError>(2)
    });

    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Pending);
    assert_eq!(client.poll(&handle).await.unwrap(), runner::JobState::Pending);

    let accepted = server.await.unwrap().unwrap();
    assert_eq!(accepted, 2);
}

#[tokio::test]
async fn k8s_client_does_not_retry_non_idempotent_post_on_transport_error() {
    let spec = sample_k8s_spec();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let list_reply = MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({ "items": [] }).to_string(),
    };
    let list_response = format_http_response(&list_reply, None);

    let server = tokio::spawn(async move {
        let (mut stream1, _) = listener.accept().await?;
        let get_req = read_http_request(&mut stream1).await?.ok_or("missing GET request")?;
        assert_eq!(get_req.method, "GET");
        stream1.write_all(list_response.as_bytes()).await?;
        stream1.flush().await?;

        let post_req = read_http_request(&mut stream1).await?.ok_or("missing POST request")?;
        assert_eq!(post_req.method, "POST");
        drop(stream1);

        let unexpected_retry =
            tokio::time::timeout(std::time::Duration::from_millis(100), listener.accept()).await;
        assert!(unexpected_retry.is_err(), "non-idempotent POST must never be retried");

        Ok::<usize, TestError>(1)
    });

    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    let err = client.submit(&spec).await.unwrap_err();
    assert!(matches!(err, runner::RunnerError::Http { .. }), "{err:?}");

    let post_count = server.await.unwrap().unwrap();
    assert_eq!(post_count, 1);
}

#[tokio::test]
async fn k8s_client_submit_finds_the_job_that_an_unanswered_request_created() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let list_response = |names: &[&str]| {
        let items: Vec<serde_json::Value> = names
            .iter()
            .map(|name| serde_json::json!({ "metadata": { "name": name }, "status": {} }))
            .collect();
        let reply = MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "items": items }).to_string(),
        };
        format_http_response(&reply, None)
    };
    let before = list_response(&["garimpo-other"]);
    let after = list_response(&["garimpo-other", handle.as_str()]);

    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await?;
        let first_list = read_http_request(&mut stream).await?.ok_or("missing first list")?;
        stream.write_all(before.as_bytes()).await?;
        let create = read_http_request(&mut stream).await?.ok_or("missing create")?;
        drop(stream);

        let (mut stream, _) = listener.accept().await?;
        let second_list = read_http_request(&mut stream).await?.ok_or("missing second list")?;
        stream.write_all(after.as_bytes()).await?;
        let extra = read_http_request(&mut stream).await?;
        assert!(extra.is_none(), "the job exists, so nothing must create it again");
        Ok::<_, TestError>([first_list.method, create.method, second_list.method])
    });

    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();
    assert!(client.can_repeat_submit());

    let unanswered = client.submit(&spec).await.unwrap_err();
    assert!(unanswered.is_transient(), "{unanswered:?}");
    let found = client.submit(&spec).await.unwrap_err();
    let runner::RunnerError::AlreadyExists { handle: name } = &found else {
        panic!("expected AlreadyExists, got {found:?}");
    };
    assert_eq!(name, handle.as_str());
    drop(client);
    assert_eq!(server.await.unwrap().unwrap(), ["GET", "POST", "GET"]);
}

#[tokio::test]
async fn k8s_client_submit_tells_an_existing_job_from_a_lost_quota_update() {
    const QUOTA_CONFLICT: &str = "Operation cannot be fulfilled on resourcequotas \
        \"garimpo-batch\": the object has been modified";
    let spec = sample_k8s_spec();
    let no_jobs = || MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({ "items": [] }).to_string(),
    };
    let conflict = |reason: &str, message: &str| MockReply {
        status: 409,
        content_type: "application/json",
        body: serde_json::json!({ "status": "Failure", "reason": reason, "message": message })
            .to_string(),
    };
    let replies = vec![
        no_jobs(),
        conflict("AlreadyExists", "jobs.batch already exists"),
        no_jobs(),
        conflict("Conflict", QUOTA_CONFLICT),
    ];
    let (addr, server_task) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    let exists = client.submit(&spec).await.unwrap_err();
    assert!(matches!(exists, runner::RunnerError::AlreadyExists { .. }), "{exists:?}");

    let lost_update = client.submit(&spec).await.unwrap_err();
    let runner::RunnerError::KubernetesApi { status, reason, message } = &lost_update else {
        panic!("expected KubernetesApi for a quota conflict, got {lost_update:?}");
    };
    assert_eq!((*status, reason.as_str(), message.as_str()), (409, "Conflict", QUOTA_CONFLICT));

    let stats = server_task.await.unwrap().unwrap();
    assert_eq!(stats.recorded.len(), 4);
}

enum BadServer {
    NeverAnswers,
    HangsUp,
    Sends(Vec<u8>),
}

async fn poll_bad_server(behavior: BadServer) -> Result<runner::RunnerError, TestError> {
    use tokio::io::AsyncWriteExt as _;

    let handle = runner::JobHandle::for_run(sample_k8s_spec().run_id);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let request_timeout = match behavior {
        BadServer::NeverAnswers => std::time::Duration::from_millis(50),
        BadServer::HangsUp | BadServer::Sends(_) => runner::k8s_client::DEFAULT_REQUEST_TIMEOUT,
    };
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await?;
        read_http_request(&mut stream).await?.ok_or("missing request")?;
        match behavior {
            BadServer::NeverAnswers => std::future::pending().await,
            BadServer::HangsUp => {},
            BadServer::Sends(bytes) => {
                drop(stream.write_all(&bytes).await);
            },
        }
        Ok::<(), TestError>(())
    });
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )?
    .with_request_timeout(request_timeout)?;
    let polled = client.poll(&handle).await;
    server.abort();
    polled.err().ok_or_else(|| "the poll of a bad server must fail".into())
}

#[tokio::test]
async fn k8s_client_poll_tells_transient_failures_from_invalid_answers() {
    let timed_out = poll_bad_server(BadServer::NeverAnswers).await.unwrap();
    assert_eq!(timed_out.to_string(), "kubernetes api request: timed out after 50ms");
    assert!(timed_out.is_transient());

    let dropped = poll_bad_server(BadServer::HangsUp).await.unwrap();
    assert!(dropped.is_transient(), "{dropped:?}");

    let cut_short = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{".to_vec();
    let cut_short = poll_bad_server(BadServer::Sends(cut_short)).await.unwrap();
    assert!(cut_short.is_transient(), "{cut_short:?}");

    let not_http =
        poll_bad_server(BadServer::Sends(b"SSH-2.0-OpenSSH\r\n\r\n".to_vec())).await.unwrap();
    assert!(matches!(not_http, runner::RunnerError::Parse { .. }), "{not_http:?}");
    assert!(!not_http.is_transient());

    let body_bytes = 8 * 1024 * 1024 + 1;
    let mut oversized =
        format!("HTTP/1.1 200 OK\r\nContent-Length: {body_bytes}\r\n\r\n").into_bytes();
    oversized.resize(oversized.len() + body_bytes, b' ');
    let oversized = poll_bad_server(BadServer::Sends(oversized)).await.unwrap();
    assert!(matches!(oversized, runner::RunnerError::Parse { .. }), "{oversized:?}");
    assert!(!oversized.is_transient());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();
    let handle = runner::JobHandle::for_run(sample_k8s_spec().run_id);
    let refused = client.poll(&handle).await.unwrap_err();
    assert!(matches!(refused, runner::RunnerError::Io { .. }), "{refused:?}");
    assert!(refused.is_transient());
}

#[tokio::test]
async fn k8s_client_caches_terminal_logs_across_chunked_reads_and_clones() {
    const CHUNK_BYTES: usize = 65_536;

    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-term", handle.as_str());

    let expected_len = CHUNK_BYTES * 3 + 123;
    let expected_body: String = (0..expected_len)
        .map(|idx| match idx % 4 {
            0 => 'a',
            1 => 'b',
            2 => 'c',
            _ => '\n',
        })
        .collect();

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Succeeded" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: expected_body.clone() },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();
    let cloned = client.clone();

    let mut collected = Vec::with_capacity(expected_len);
    let mut offset = 0_u64;
    let mut step = 0_usize;
    loop {
        let reader = if step % 2 == 0 { &client } else { &cloned };
        let chunk = reader.read_logs(&handle, offset, CHUNK_BYTES).await.unwrap();
        collected.extend_from_slice(&chunk.bytes);
        offset = chunk.next_offset;
        step += 1;
        if chunk.complete {
            assert_eq!(offset, u64::try_from(expected_len).unwrap());
            break;
        }
        assert_eq!(chunk.bytes.len(), CHUNK_BYTES);
    }

    assert_eq!(step, 4);
    assert_eq!(collected, expected_body.as_bytes());

    let zero_at_start = cloned.read_logs(&handle, 0, 0).await.unwrap();
    assert_eq!(zero_at_start.bytes, b"");
    assert_eq!(zero_at_start.next_offset, 0);
    assert!(!zero_at_start.complete);

    let past_eof_offset = u64::try_from(expected_len + 50).unwrap();
    let past_eof = client.read_logs(&handle, past_eof_offset, CHUNK_BYTES).await.unwrap();
    assert_eq!(past_eof.bytes, b"");
    assert_eq!(past_eof.next_offset, past_eof_offset);
    assert!(past_eof.complete);

    let zero_at_eof =
        client.read_logs(&handle, u64::try_from(expected_len).unwrap(), 0).await.unwrap();
    assert_eq!(zero_at_eof.bytes, b"");
    assert_eq!(zero_at_eof.next_offset, u64::try_from(expected_len).unwrap());
    assert!(zero_at_eof.complete);

    let recorded = server.await.unwrap().unwrap().recorded;
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0].method, "GET");
    assert!(recorded[0].path.contains("/pods?labelSelector="));
    assert_eq!(recorded[1].method, "GET");
    assert!(recorded[1].path.contains("/log?container="));
}

#[tokio::test]
async fn k8s_client_bypasses_cache_for_running_pods_errors_and_evicts_on_cancel() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-edge", handle.as_str());

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Running" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "part1\n".to_owned() },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Running" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "part1\npart2\n".to_owned() },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Failed" } }]
            })
            .to_string(),
        },
        MockReply {
            status: 400,
            content_type: "application/json",
            body: serde_json::json!({ "reason": "BadRequest", "message": "log unavailable" })
                .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Failed" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "final-log".to_owned() },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "status": "Success" }).to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({
                "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Failed" } }]
            })
            .to_string(),
        },
        MockReply { status: 200, content_type: "text/plain", body: "post-cancel".to_owned() },
    ];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    let run1 = client.read_logs(&handle, 0, 100).await.unwrap();
    assert_eq!(run1.text_lossy(), "part1\n");
    assert!(!run1.complete);

    let run2 = client.read_logs(&handle, run1.next_offset, 100).await.unwrap();
    assert_eq!(run2.text_lossy(), "part2\n");
    assert!(!run2.complete);

    let err = client.read_logs(&handle, 0, 100).await.unwrap_err();
    assert!(matches!(err, runner::RunnerError::KubernetesApi { status: 400, .. }), "{err:?}");

    let term1 = client.read_logs(&handle, 0, 5).await.unwrap();
    assert_eq!(term1.text_lossy(), "final");
    assert!(!term1.complete);

    let term2 = client.read_logs(&handle, 5, 100).await.unwrap();
    assert_eq!(term2.text_lossy(), "-log");
    assert!(term2.complete);

    client.cancel(&handle).await.unwrap();

    let after_cancel = client.read_logs(&handle, 0, 100).await.unwrap();
    assert_eq!(after_cancel.text_lossy(), "post-cancel");
    assert!(after_cancel.complete);

    let recorded = server.await.unwrap().unwrap().recorded;
    assert_eq!(recorded.len(), 11);
}

fn k8s_log_accept_allowed(accept: Option<&str>) -> bool {
    let Some(raw) = accept else {
        return true;
    };
    raw.split(',').any(|entry| {
        let media = entry.split(';').next().unwrap_or("").trim();
        matches!(
            media,
            "*/*" | "application/json" | "application/yaml" | "application/vnd.kubernetes.protobuf"
        )
    })
}

#[tokio::test]
async fn k8s_client_read_logs_accept_header_passes_server_rejecting_text_plain_with_406() {
    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-fuzz", handle.as_str());
    let log_path = format!("/api/v1/namespaces/garimpo/pods/{pod_name}/log?container=runner");
    let expected_log = concat!(
        "#2\tINITED cov: 12 ft: 24 corp: 2/16b lim: 4 exec/s: 0 rss: 32Mb\n",
        "#1024\tpulse  cov: 64 ft: 128 corp: 4/32b lim: 64 exec/s: 512 rss: 36Mb\n",
        "#4096\tDONE   cov: 128 ft: 256 corp: 6/48b lim: 4096 exec/s: 2048 rss: 40Mb\n",
    );
    let pod_list_reply = MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({
            "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Succeeded" } }]
        })
        .to_string(),
    };
    let not_acceptable_reply = MockReply {
        status: 406,
        content_type: "application/json",
        body: serde_json::json!({
            "reason": "NotAcceptable",
            "message": concat!(
                "only the following media types are accepted: ",
                "application/json, application/yaml, application/vnd.kubernetes.protobuf",
            ),
        })
        .to_string(),
    };
    let ok_log_reply =
        MockReply { status: 200, content_type: "text/plain", body: expected_log.to_owned() };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let mut recorded = Vec::new();
        while recorded.len() < 3 {
            let (mut stream, _) = listener.accept().await?;
            while recorded.len() < 3 {
                let Some(req) = read_http_request(&mut stream).await? else {
                    break;
                };
                let close = req
                    .headers
                    .get("connection")
                    .is_some_and(|val| val.eq_ignore_ascii_case("close"));
                let reply = if req.path.contains("/pods?") {
                    &pod_list_reply
                } else if k8s_log_accept_allowed(req.headers.get("accept").map(String::as_str)) {
                    &ok_log_reply
                } else {
                    &not_acceptable_reply
                };
                recorded.push(req);
                let response =
                    format_http_response(reply, if close { Some("close") } else { None });
                stream.write_all(response.as_bytes()).await?;
                stream.flush().await?;
                if close {
                    stream.shutdown().await?;
                    break;
                }
            }
        }
        Ok::<Vec<RecordedRequest>, TestError>(recorded)
    });

    let mut probe = tokio::net::TcpStream::connect(addr).await.unwrap();
    let raw_request = format!(
        "GET {log_path} HTTP/1.1\r\nHost: {addr}\r\nAccept: text/plain\r\nConnection: close\r\n\r\n"
    );
    probe.write_all(raw_request.as_bytes()).await.unwrap();
    let mut probe_response = String::new();
    probe.read_to_string(&mut probe_response).await.unwrap();
    assert!(probe_response.starts_with("HTTP/1.1 406 Not Acceptable\r\n"), "{probe_response}");
    assert!(probe_response.contains("NotAcceptable"), "{probe_response}");

    let config = runner::K8sRunnerConfig {
        namespace: "garimpo".to_owned(),
        ..runner::K8sRunnerConfig::default()
    };
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        config,
    )
    .unwrap();

    let chunk = client.read_logs(&handle, 0, 65_536).await.unwrap();
    assert_eq!(chunk.text_lossy(), expected_log);
    assert!(chunk.complete);

    let recorded = server.await.unwrap().unwrap();
    assert_eq!(recorded.len(), 3);
    assert_eq!(recorded[0].headers.get("accept").map(String::as_str), Some("text/plain"));
    assert_eq!(recorded[1].headers.get("accept").map(String::as_str), Some("application/json"));
    assert_eq!(recorded[2].method, "GET");
    assert_eq!(recorded[2].path, log_path);
    assert_eq!(recorded[2].headers.get("accept").map(String::as_str), Some("*/*"));
}

#[tokio::test]
async fn k8s_client_submit_distinguishes_cluster_refusals_from_server_errors() {
    let spec = sample_k8s_spec();
    let config = runner::K8sRunnerConfig {
        namespace: "garimpo-jobs".to_owned(),
        ..runner::K8sRunnerConfig::default()
    };
    let denial_message = concat!(
        "jobs.batch \"garimpo-01a292c95dc872e2a85d6bad210b0ffc\" is forbidden: ",
        "ValidatingAdmissionPolicy 'garimpo-batch' with binding 'garimpo-batch' denied request: ",
        "Batch requests must equal limits and fit the garimpo-batch CPU and memory quota.",
    );

    let replies = vec![
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "items": [] }).to_string(),
        },
        MockReply {
            status: 422,
            content_type: "application/json",
            body: serde_json::json!({
                "status": "Failure",
                "reason": "Invalid",
                "message": denial_message,
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "items": [] }).to_string(),
        },
        MockReply {
            status: 403,
            content_type: "application/json",
            body: serde_json::json!({
                "status": "Failure",
                "reason": "Forbidden",
                "message": "exceeded quota: garimpo-batch",
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "items": [] }).to_string(),
        },
        MockReply {
            status: 500,
            content_type: "application/json",
            body: serde_json::json!({
                "status": "Failure",
                "reason": "InternalError",
                "message": "etcd timeout",
            })
            .to_string(),
        },
        MockReply {
            status: 200,
            content_type: "application/json",
            body: serde_json::json!({ "items": [] }).to_string(),
        },
        MockReply {
            status: 422,
            content_type: "application/json",
            body: serde_json::json!({
                "status": "Failure",
                "reason": "Invalid",
                "message": "é".repeat(5_000),
            })
            .to_string(),
        },
    ];

    let (addr, server_task) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        config,
    )
    .unwrap();

    let refused_422 = client.submit(&spec).await.unwrap_err();
    match refused_422 {
        runner::RunnerError::JobRefused { status, reason, message } => {
            assert_eq!(status, 422);
            assert_eq!(reason, "Invalid");
            assert_eq!(message, denial_message);
        },
        other => panic!("expected JobRefused for 422 admission denial, got {other:?}"),
    }

    let refused_403 = client.submit(&spec).await.unwrap_err();
    match refused_403 {
        runner::RunnerError::JobRefused { status, reason, message } => {
            assert_eq!(status, 403);
            assert_eq!(reason, "Forbidden");
            assert_eq!(message, "exceeded quota: garimpo-batch");
        },
        other => panic!("expected JobRefused for 403 quota denial, got {other:?}"),
    }

    let server_err = client.submit(&spec).await.unwrap_err();
    match server_err {
        runner::RunnerError::KubernetesApi { status, reason, message } => {
            assert_eq!(status, 500);
            assert_eq!(reason, "InternalError");
            assert_eq!(message, "etcd timeout");
        },
        other => panic!("expected KubernetesApi for 500 error, got {other:?}"),
    }

    let oversized = client.submit(&spec).await.unwrap_err();
    match oversized {
        runner::RunnerError::JobRefused { status, reason, message } => {
            assert_eq!(status, 422);
            assert_eq!(reason, "Invalid");
            assert!(message.len() <= 4_096);
            assert_ne!(message, "");
        },
        other => panic!("expected bounded JobRefused for oversized message, got {other:?}"),
    }

    let stats = server_task.await.unwrap().unwrap();
    assert_eq!(stats.recorded.len(), 8);
}

#[tokio::test]
async fn k8s_client_read_logs_past_eight_mib_downloads_the_log_once_per_window() {
    const CHUNK_BYTES: usize = 65_536;

    let spec = sample_k8s_spec();
    let handle = runner::JobHandle::for_run(spec.run_id);
    let pod_name = format!("{}-large", handle.as_str());

    let oversized_len = 9 * 1024 * 1024;
    let tail_marker = "TAIL-MARKER-END\n";
    let mut oversized_body = String::with_capacity(oversized_len);
    oversized_body.push_str("HEAD-MARKER-START\n");
    while oversized_body.len() + tail_marker.len() < oversized_len {
        oversized_body.push_str("0123456789abcdef");
    }
    oversized_body.truncate(oversized_len - tail_marker.len());
    oversized_body.push_str(tail_marker);
    assert_eq!(oversized_body.len(), oversized_len);

    let pod_succeeded_reply = || MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({
            "items": [{ "metadata": { "name": pod_name }, "status": { "phase": "Succeeded" } }]
        })
        .to_string(),
    };
    let large_log_reply =
        || MockReply { status: 200, content_type: "text/plain", body: oversized_body.clone() };

    let replies =
        vec![pod_succeeded_reply(), large_log_reply(), pod_succeeded_reply(), large_log_reply()];

    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    let first = client.read_logs(&handle, 0, usize::MAX).await.unwrap();
    assert_eq!(first.bytes.len(), runner::spec::LOG_READ_MAX_BYTES);
    assert_eq!(first.next_offset, u64::try_from(runner::spec::LOG_READ_MAX_BYTES).unwrap());
    assert!(!first.complete);

    let mut collected = first.bytes;
    let mut offset = first.next_offset;
    for _ in 0..oversized_len.div_ceil(CHUNK_BYTES) {
        let chunk = client.read_logs(&handle, offset, CHUNK_BYTES).await.unwrap();
        assert_ne!(chunk.bytes, b"");
        collected.extend_from_slice(&chunk.bytes);
        offset = chunk.next_offset;
        if chunk.complete {
            break;
        }
    }
    assert_eq!(offset, u64::try_from(oversized_len).unwrap());
    assert!(collected == oversized_body.as_bytes(), "the chunks differ from the pod's log");

    let past_eof_offset = u64::try_from(oversized_len + 64).unwrap();
    let past_eof = client.read_logs(&handle, past_eof_offset, CHUNK_BYTES).await.unwrap();
    assert_eq!(past_eof.bytes, b"");
    assert_eq!(past_eof.next_offset, past_eof_offset);
    assert!(past_eof.complete);

    let stats = server.await.unwrap().unwrap();
    assert_eq!(stats.recorded.len(), 4);
    assert_eq!(stats.accepted_connections, 1);
}

#[tokio::test]
async fn k8s_client_read_logs_past_eight_mib_of_a_running_pod_never_completes() {
    let handle = runner::JobHandle::for_run(sample_k8s_spec().run_id);
    let body = "0123456789abcdef".repeat(9 * 1024 * 1024 / 16);
    let body_len = u64::try_from(body.len()).unwrap();
    let pod_running_reply = || MockReply {
        status: 200,
        content_type: "application/json",
        body: serde_json::json!({
            "items": [{ "metadata": { "name": "big" }, "status": { "phase": "Running" } }]
        })
        .to_string(),
    };
    let log_reply = || MockReply { status: 200, content_type: "text/plain", body: body.clone() };
    let replies = vec![
        pod_running_reply(),
        log_reply(),
        pod_running_reply(),
        log_reply(),
        pod_running_reply(),
        log_reply(),
    ];
    let (addr, server) = spawn_mock_k8s(replies).await.unwrap();
    let client = runner::K8sClient::new_http(
        &addr.ip().to_string(),
        addr.port(),
        "sa-jwt".to_owned(),
        runner::K8sRunnerConfig::default(),
    )
    .unwrap();

    let empty = client.read_logs(&handle, 0, 0).await.unwrap();
    assert_eq!((empty.bytes.len(), empty.next_offset, empty.complete), (0, 0, false));

    let tail = client.read_logs(&handle, body_len - 16, 4096).await.unwrap();
    assert_eq!(tail.bytes, b"0123456789abcdef");
    assert_eq!((tail.next_offset, tail.complete), (body_len, false));

    let at_end = client.read_logs(&handle, body_len, 4096).await.unwrap();
    assert_eq!((at_end.bytes.len(), at_end.next_offset, at_end.complete), (0, body_len, false));

    let stats = server.await.unwrap().unwrap();
    assert_eq!(stats.recorded.len(), 6);
    assert_eq!(stats.accepted_connections, 1);
}
