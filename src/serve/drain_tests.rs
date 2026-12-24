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
        state,
        draining,
        drain,
        mut tasks,
        ..
    } = crate::testing::Served::start().await.unwrap();
    let rest = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let rest_address = rest.local_addr().unwrap();
    tasks.spawn("REST", |stop| crate::serve::rest(rest, state, draining, stop.closed()));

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
    assert!(matches!(ran, crate::Ran::Stopped { .. }));
    let grpc_address = grpc_url.strip_prefix("http://").unwrap();
    assert!(tokio::net::TcpStream::connect(grpc_address).await.is_err());
    assert!(tokio::net::TcpStream::connect(rest_address).await.is_err());
}
