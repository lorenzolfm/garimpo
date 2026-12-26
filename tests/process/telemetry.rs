const DURATION_BUCKETS: [f64; 14] =
    [0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0];

const KEY_CHECK: &str = "key check";

const NO_LOGIN_SWEEP: &str = "no-login session sweep";

const CRON_SLOT: &str = "cron slot";

const OUTBOX_CLAIM: &str = "outbox claim";

const CI_LEASE_REAP: &str = "ci lease reap";

const DELIVERY_GAUGES: &str = "delivery gauges";

fn traces_of(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
    name: &str,
) -> std::collections::BTreeSet<Vec<u8>> {
    let named = spans.iter().filter(|(_, span)| span.name == name);
    named.map(|(_, span)| span.trace_id.clone()).collect()
}

fn background_traces(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
) -> std::collections::BTreeSet<Vec<u8>> {
    let mut traces = traces_of(spans, CRON_SLOT);
    traces.extend(traces_of(spans, OUTBOX_CLAIM));
    traces.extend(traces_of(spans, CI_LEASE_REAP));
    traces.extend(traces_of(spans, DELIVERY_GAUGES));
    traces
}

fn without_background(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
) -> Vec<(
    opentelemetry_proto::tonic::resource::v1::Resource,
    opentelemetry_proto::tonic::trace::v1::Span,
)> {
    let mut theirs = background_traces(spans);
    theirs.extend(traces_of(spans, KEY_CHECK));
    theirs.extend(traces_of(spans, NO_LOGIN_SWEEP));
    let others = spans.iter().filter(|(_, span)| !theirs.contains(&span.trace_id));
    others.cloned().collect()
}

async fn leader_elsewhere(database_url: &str) -> database_runtime::lock::Held {
    crate::hold(database_url, database_runtime::lock::Lock::Leader).await
}

async fn health_check(channel: tonic::transport::Channel, traceparent: Option<&str>) {
    let mut request =
        tonic::Request::new(tonic_health::pb::HealthCheckRequest { service: String::new() });
    if let Some(traceparent) = traceparent {
        request
            .metadata_mut()
            .insert("traceparent", tonic::metadata::MetadataValue::try_from(traceparent).unwrap());
    }
    let health = tonic_health::pb::health_client::HealthClient::new(channel)
        .check(request)
        .await
        .unwrap()
        .into_inner();
    assert_eq!(health.status(), tonic_health::pb::health_check_response::ServingStatus::Serving);
}

fn traceparent(trace: &str, parent: &str) -> String {
    format!("00-{trace}-{parent}-01")
}

fn span_named<'spans>(
    spans: &'spans [(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
    name: &str,
) -> &'spans opentelemetry_proto::tonic::trace::v1::Span {
    let named: Vec<_> = spans.iter().filter(|(_, span)| span.name == name).collect();
    assert_eq!(named.len(), 1, "{name}: {:?}", names(spans));
    &named[0].1
}

fn names(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
) -> Vec<&str> {
    spans.iter().map(|(_, span)| span.name.as_str()).collect()
}

fn claimed_cron_keys(
    spans: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::trace::v1::Span,
    )],
) -> std::collections::BTreeSet<String> {
    let slots = spans.iter().filter(|(_, span)| span.name == CRON_SLOT);
    slots
        .filter(|(_, span)| attribute(&span.attributes, "cron.run").as_deref() == Some("claimed"))
        .filter_map(|(_, span)| attribute(&span.attributes, "cron.key"))
        .collect()
}

fn attribute(
    attributes: &[opentelemetry_proto::tonic::common::v1::KeyValue],
    key: &str,
) -> Option<String> {
    crate::collector::attribute(attributes, key)
}

fn histogram_points(
    metrics: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::metrics::v1::Metric,
    )],
    name: &str,
) -> Vec<Vec<opentelemetry_proto::tonic::common::v1::KeyValue>> {
    let mut buckets = DURATION_BUCKETS.to_vec();
    if name == "rpc.server.call.duration" {
        buckets.extend([15.0, 30.0, 60.0, 120.0]);
    }
    histogram_counts(metrics, name, &buckets).into_iter().map(|(point, _)| point).collect()
}

fn histogram_counts(
    metrics: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::metrics::v1::Metric,
    )],
    name: &str,
    buckets: &[f64],
) -> Vec<(Vec<opentelemetry_proto::tonic::common::v1::KeyValue>, u64)> {
    let last = metrics.iter().rev().find(|(_, metric)| metric.name == name);
    let Some((_, metric)) = last else {
        panic!("{name}: {:?}", metrics.iter().map(|(_, metric)| &metric.name).collect::<Vec<_>>());
    };
    let Some(opentelemetry_proto::tonic::metrics::v1::metric::Data::Histogram(histogram)) =
        &metric.data
    else {
        panic!("{name}: {:?}", metric.data);
    };
    assert_eq!(
        histogram.aggregation_temporality(),
        opentelemetry_proto::tonic::metrics::v1::AggregationTemporality::Cumulative,
        "{name}"
    );
    let points = histogram.data_points.iter();
    points
        .map(|point| {
            assert_eq!(point.explicit_bounds, buckets, "{name}");
            (point.attributes.clone(), point.count)
        })
        .collect()
}

fn lines_with<'text>(text: &'text str, parts: &[&str]) -> Vec<&'text str> {
    text.lines().filter(|line| parts.iter().all(|part| line.contains(part))).collect()
}

#[tokio::test]
async fn with_no_endpoint_the_server_runs_and_exports_nothing() {
    let mut booted = crate::booted::Booted::start_on_its_own("with_no_endpoint", &[]).await;
    health_check(booted.channel().await, None).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");

    let ended = booted.terminate().await;
    ended.well();
    let grpc = lines_with(&ended.stdout, &[" INFO ", "gRPC request", "trace_id="]);
    assert_eq!(grpc.len(), 1, "{}", ended.stdout);
    let http =
        lines_with(&ended.stdout, &[" INFO ", "HTTP request", "route=\"/healthz\"", "trace_id="]);
    assert_eq!(http.len(), 1, "{}", ended.stdout);
}

#[tokio::test]
async fn each_request_arrives_as_a_span_a_log_record_and_metrics() {
    let collector = crate::collector::Collector::start().await;
    let test_database = database::testing::test_database().await;
    let endpoint = collector.endpoint();
    let environment = [
        ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()),
        ("OTEL_RESOURCE_ATTRIBUTES", "service.namespace=tests,deployment.environment.name=test"),
    ];
    let _leader = leader_elsewhere(test_database.url()).await;
    let mut booted =
        crate::booted::Booted::start("each_request_arrives", test_database.url(), &environment)
            .await;

    let grpc_trace = "4bf92f3577b34da6a3ce929d0e0e4736";
    let rest_trace = "0af7651916cd43dd8448eb211c80319c";
    let (grpc_parent, rest_parent) = ("00f067aa0ba902b7", "b7ad6b7169203331");
    health_check(booted.channel().await, Some(&traceparent(grpc_trace, grpc_parent))).await;
    let traceparent = traceparent(rest_trace, rest_parent);
    let response = crate::booted::rest(
        booted.rest_address,
        "GET",
        "/healthz",
        &[("traceparent", &traceparent)],
        "",
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    let ended = booted.terminate().await;
    ended.well();

    let paths: std::collections::BTreeSet<_> = collector.paths().into_iter().collect();
    assert_eq!(
        paths,
        std::collections::BTreeSet::from(
            ["/v1/logs", "/v1/metrics", "/v1/traces"].map(str::to_owned)
        )
    );
    for export in collector.exports() {
        assert_eq!(export.headers["content-type"], "application/x-protobuf", "{}", export.path);
        assert_eq!(export.headers["content-encoding"], "gzip", "{}", export.path);
    }

    let spans = collector.spans();
    let grpc = span_named(&spans, "grpc.health.v1.Health/Check");
    assert_eq!(grpc.kind(), opentelemetry_proto::tonic::trace::v1::span::SpanKind::Server);
    assert_eq!(
        (crate::collector::hex(&grpc.trace_id), crate::collector::hex(&grpc.parent_span_id)),
        (grpc_trace.to_owned(), grpc_parent.to_owned())
    );
    assert_eq!(attribute(&grpc.attributes, "rpc.system.name").as_deref(), Some("grpc"));
    assert_eq!(
        attribute(&grpc.attributes, "rpc.method").as_deref(),
        Some("grpc.health.v1.Health/Check")
    );
    assert_eq!(attribute(&grpc.attributes, "rpc.response.status_code").as_deref(), Some("OK"));

    let http = span_named(&spans, "GET /healthz");
    assert_eq!(http.kind(), opentelemetry_proto::tonic::trace::v1::span::SpanKind::Server);
    assert_eq!(
        (crate::collector::hex(&http.trace_id), crate::collector::hex(&http.parent_span_id)),
        (rest_trace.to_owned(), rest_parent.to_owned())
    );
    for (key, value) in [
        ("http.request.method", "GET"),
        ("http.route", "/healthz"),
        ("http.response.status_code", "204"),
        ("url.scheme", "http"),
    ] {
        assert_eq!(attribute(&http.attributes, key).as_deref(), Some(value), "{key}");
    }

    let logs = collector.logs();
    for (message, trace, span) in
        [("gRPC request", grpc_trace, grpc), ("HTTP request", rest_trace, http)]
    {
        let records: Vec<_> =
            logs.iter().filter(|(_, record)| crate::collector::body(record) == message).collect();
        assert_eq!(records.len(), 1, "{message}");
        let (_, record) = records[0];
        assert_eq!(crate::collector::hex(&record.trace_id), trace, "{message}");
        assert_eq!(record.span_id, span.span_id, "{message}");
        assert_eq!(record.severity_text, "INFO", "{message}");
        let line = lines_with(&ended.stdout, &[message, &format!("trace_id={trace}")]);
        assert_eq!(line.len(), 1, "{message}: {}", ended.stdout);
    }

    let metrics = collector.metrics();
    let http_points = histogram_points(&metrics, "http.server.request.duration");
    assert!(
        http_points.iter().any(|point| {
            attribute(point, "http.route").as_deref() == Some("/healthz")
                && attribute(point, "http.response.status_code").as_deref() == Some("204")
                && attribute(point, "http.request.method").as_deref() == Some("GET")
        }),
        "{http_points:?}"
    );
    let grpc_points = histogram_points(&metrics, "rpc.server.call.duration");
    assert!(
        grpc_points.iter().any(|point| {
            attribute(point, "rpc.method").as_deref() == Some("grpc.health.v1.Health/Check")
                && attribute(point, "rpc.response.status_code").as_deref() == Some("OK")
        }),
        "{grpc_points:?}"
    );
    let metric_names: std::collections::BTreeSet<_> =
        metrics.iter().map(|(_, metric)| metric.name.as_str()).collect();
    for name in ["db.client.connection.wait_time", "db.client.connection.count"] {
        assert!(metric_names.contains(name), "{name}: {metric_names:?}");
    }

    let keys = [
        "service.name",
        "service.version",
        "service.instance.id",
        "service.namespace",
        "deployment.environment.name",
    ];
    let resources = spans
        .iter()
        .map(|(resource, _)| resource)
        .chain(logs.iter().map(|(resource, _)| resource))
        .chain(metrics.iter().map(|(resource, _)| resource));
    let seen: std::collections::BTreeSet<Vec<_>> = resources
        .map(|resource| {
            keys.iter().map(|key| crate::collector::attribute(&resource.attributes, key)).collect()
        })
        .collect();
    assert_eq!(seen.len(), 1, "{seen:?}");
    let resource = seen.into_iter().next().unwrap();
    assert_eq!(resource[0].as_deref(), Some("garimpo"));
    assert_eq!(resource[1].as_deref(), Some(crate::booted::VERSION));
    assert!(resource[2].as_ref().is_some_and(|id| id.len() == 36), "{resource:?}");
    assert_eq!(resource[3].as_deref(), Some("tests"));
    assert_eq!(resource[4].as_deref(), Some("test"));
}

#[tokio::test]
async fn an_unknown_path_or_method_is_a_constant() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str())];
    let mut booted =
        crate::booted::Booted::start_on_its_own("an_unknown_path_or_method", &environment).await;

    let response =
        crate::booted::rest(booted.rest_address, "GET", "/probe-path-sent?q=probe-query", &[], "")
            .await;
    assert!(response.starts_with("HTTP/1.1 404 Not Found\r\n"), "{response}");
    let mut client = tonic::client::Grpc::new(booted.channel().await);
    client.ready().await.unwrap();
    let codec = tonic_prost::ProstCodec::<(), ()>::default();
    let path = tonic::codegen::http::uri::PathAndQuery::from_static(
        "/garimpo.v1.GarimpoService/ProbeMethodSent",
    );
    let status = client.unary(tonic::Request::new(()), path, codec).await.unwrap_err();
    assert_eq!(status.code(), tonic::Code::Unimplemented, "{status:?}");
    booted.terminate().await.well();

    for export in collector.exports() {
        let bytes = String::from_utf8_lossy(&export.bytes);
        for sent in ["probe-path-sent", "probe-query", "ProbeMethodSent"] {
            assert!(!bytes.contains(sent), "{sent} in {}", export.path);
        }
    }

    let metrics = collector.metrics();
    let http = histogram_points(&metrics, "http.server.request.duration");
    let not_found: Vec<_> = http
        .iter()
        .filter(|point| attribute(point, "http.response.status_code").as_deref() == Some("404"))
        .collect();
    assert_eq!(not_found.len(), 1, "{http:?}");
    assert_eq!(attribute(not_found[0], "http.route"), None);
    let grpc = histogram_points(&metrics, "rpc.server.call.duration");
    let unknown: Vec<_> = grpc
        .iter()
        .filter(|point| {
            attribute(point, "rpc.response.status_code").as_deref() == Some("UNIMPLEMENTED")
        })
        .collect();
    assert_eq!(unknown.len(), 1, "{grpc:?}");
    assert_eq!(attribute(unknown[0], "rpc.method").as_deref(), Some("_OTHER"));

    let spans = collector.spans();
    let http = span_named(&spans, "GET");
    assert_eq!(attribute(&http.attributes, "http.route"), None);
    let grpc = span_named(&spans, "_OTHER");
    assert_eq!(attribute(&grpc.attributes, "error.type").as_deref(), Some("UNIMPLEMENTED"));
}

#[tokio::test]
async fn each_signal_goes_to_its_own_endpoint_with_the_headers() {
    let (all, traces, logs, metrics) = (
        crate::collector::Collector::start().await,
        crate::collector::Collector::start().await,
        crate::collector::Collector::start().await,
        crate::collector::Collector::start().await,
    );
    let all_endpoint = all.endpoint();
    let traces_endpoint = format!("{}/v1/traces", traces.endpoint());
    let logs_endpoint = format!("{}/v1/logs", logs.endpoint());
    let metrics_endpoint = format!("{}/v1/metrics", metrics.endpoint());
    let environment = [
        ("OTEL_EXPORTER_OTLP_ENDPOINT", all_endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", traces_endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_LOGS_ENDPOINT", logs_endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_METRICS_ENDPOINT", metrics_endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_HEADERS", "authorization=Bearer%20a-token,x-scope-orgid=tenant"),
    ];
    let booted =
        crate::booted::Booted::start_on_its_own("each_signal_goes_to_its_own", &environment).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    booted.terminate().await.well();

    assert_eq!(all.paths(), [""; 0]);
    for (collector, path) in
        [(&traces, "/v1/traces"), (&logs, "/v1/logs"), (&metrics, "/v1/metrics")]
    {
        assert_eq!(collector.paths(), [path]);
        for export in collector.exports() {
            assert_eq!(export.headers["authorization"], "Bearer a-token", "{path}");
            assert_eq!(export.headers["x-scope-orgid"], "tenant", "{path}");
        }
    }
    assert_ne!(traces.spans().len(), 0);
    assert_ne!(logs.logs().len(), 0);
    assert_ne!(metrics.metrics().len(), 0);
}

const PASSWORD: &str = "the-password-of-the-database-url";
const HEADER: &str = "the-value-of-the-exporters-header";

const SECRETS: [&str; 7] = [
    PASSWORD,
    HEADER,
    crate::SENSITIVE.1,
    crate::REGULAR.1,
    crate::TOTP.1,
    crate::ADMIN_LOG.1,
    crate::BLIND_INDEX.1,
];

#[tokio::test]
async fn no_secret_is_exported_or_written() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let headers = format!("authorization=Bearer%20{HEADER}");
    let environment = [
        ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()),
        ("OTEL_EXPORTER_OTLP_HEADERS", headers.as_str()),
        ("RUST_LOG", "trace"),
    ];
    let test_database = database::testing::test_database().await;
    let url = test_database.url();
    let separator = if url.contains('?') { '&' } else { '?' };
    let reached = format!("{url}{separator}password={PASSWORD}");
    let mut booted =
        crate::booted::Booted::start("no_secret_reached", &reached, &environment).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    health_check(booted.channel().await, None).await;
    let reached = booted.terminate().await;

    let unreached = format!("postgres://garimpo:{PASSWORD}@127.0.0.1:1/garimpo");
    let unreached =
        crate::booted::Booted::refused("no_secret_unreached", &unreached, &environment).await;

    reached.well();
    assert_eq!(unreached.stderr, "");
    for ended in [&reached, &unreached] {
        for secret in SECRETS {
            assert!(!ended.stdout.contains(secret), "{secret} on stdout");
        }
    }
    let failed = [" ERROR ", "the migrations' lock: connecting: error connecting to server"];
    assert_eq!(lines_with(&unreached.stdout, &failed).len(), 1);

    let exports = collector.exports();
    assert!(exports.iter().any(|export| export.path == "/v1/logs"));
    for export in exports {
        assert_eq!(export.headers["authorization"], format!("Bearer {HEADER}").as_str());
        let bytes = String::from_utf8_lossy(&export.bytes);
        for secret in SECRETS {
            assert!(!bytes.contains(secret), "{secret} in {}", export.path);
        }
    }
}

#[tokio::test]
async fn a_log_just_before_sigterm_reaches_the_collector() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str())];
    let booted =
        crate::booted::Booted::start_on_its_own("a_log_just_before_sigterm", &environment).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    booted.terminate().await.well();

    let logs = collector.logs();
    let requests: Vec<_> = logs
        .iter()
        .filter(|(_, record)| crate::collector::body(record) == "HTTP request")
        .collect();
    assert_eq!(requests.len(), 1, "{logs:?}");
}

#[tokio::test]
async fn with_the_collector_down_the_server_serves_and_exits() {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    serves_and_exits_well("with_the_collector_down", &endpoint).await;
}

#[tokio::test]
async fn with_the_collector_hung_the_server_serves_and_exits() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let mut held = Vec::new();
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            held.push(stream);
        }
    });
    serves_and_exits_well("with_the_collector_hung", &endpoint).await;
}

async fn serves_and_exits_well(name: &str, endpoint: &str) {
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint)];
    let mut booted = crate::booted::Booted::start_on_its_own(name, &environment).await;
    health_check(booted.channel().await, None).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    booted.terminate().await.well();
}

#[tokio::test]
async fn an_idle_server_exports_no_spans_or_logs() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()), ("RUST_LOG", "trace")];
    let test_database = database::testing::test_database().await;
    let switcher = database::testing::Switcher::new(test_database.url()).await.unwrap();
    let keys = [
        "artifact-retention",
        "batch-scheduler-tick",
        "check-fixes",
        "ci-schedule-tick",
        "enqueue-analyses",
        "expire-passkey-challenges",
        "expire-totp-enrolments",
        "prune-cron-runs",
        "prune-webhook-payloads",
        "reflect-insights",
        "sentinel-sweep",
        "track-suggestions",
    ];
    switcher.on(&keys).await.unwrap();
    let booted =
        crate::booted::Booted::start("an_idle_server", test_database.url(), &environment).await;
    let all_keys = std::collections::BTreeSet::from(keys.map(str::to_owned));
    let seen = || claimed_cron_keys(&collector.spans());
    let waited = tokio::time::timeout(crate::WAIT_MAX, async {
        while seen() != all_keys {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    });
    let waited = waited.await;
    assert!(waited.is_ok(), "crons claimed {:?} of {all_keys:?}", seen());
    booted.terminate().await.well();

    let spans = collector.spans();
    assert_eq!(names(&without_background(&spans)), ["read transaction"]);
    assert_eq!(traces_of(&spans, KEY_CHECK).len(), 1);
    assert_eq!(traces_of(&spans, NO_LOGIN_SWEEP).len(), 1);
    assert_eq!(traces_of(&spans, DELIVERY_GAUGES).len(), 1);
    assert_eq!(claimed_cron_keys(&spans), all_keys);
    let runs: std::collections::BTreeSet<_> = spans
        .iter()
        .filter(|(_, span)| span.name == CRON_SLOT)
        .map(|(_, span)| attribute(&span.attributes, "cron.run"))
        .collect();
    let on = std::collections::BTreeSet::from(["claimed", "taken"].map(|run| Some(run.to_owned())));
    assert!(runs.is_subset(&on), "{runs:?}");

    let background = background_traces(&spans);
    let (of_background, others): (Vec<_>, Vec<_>) =
        collector.logs().into_iter().partition(|(_, record)| background.contains(&record.trace_id));
    let of_crons: std::collections::BTreeSet<_> =
        of_background.iter().map(|(_, record)| crate::collector::body(record)).collect();
    for ran in ["cron run started", "cron run ended"] {
        assert!(of_crons.contains(ran), "{ran}: {of_crons:?}");
    }
    let logs: std::collections::BTreeSet<_> =
        others.iter().map(|(_, record)| crate::collector::body(record)).collect();
    let boot_and_stop = [
        "migrated",
        "the keys are the database's",
        "gRPC listening",
        "REST listening",
        "MCP listening",
        "admin gRPC listening",
        "leading",
        "draining",
        "the leader's tasks stopped, so its lock goes",
    ];
    assert_eq!(logs, std::collections::BTreeSet::from(boot_and_stop.map(str::to_owned)));
}

#[tokio::test]
async fn otlp_logs_off_leaves_the_rest() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment =
        [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()), ("OTEL_LOGS_EXPORTER", "none")];
    let booted = crate::booted::Booted::start_on_its_own("otlp_logs_off", &environment).await;
    let response = crate::booted::rest(booted.rest_address, "GET", "/healthz", &[], "").await;
    assert!(response.starts_with("HTTP/1.1 204 No Content\r\n"), "{response}");
    let ended = booted.terminate().await;
    ended.well();

    let paths: std::collections::BTreeSet<_> = collector.paths().into_iter().collect();
    assert_eq!(
        paths,
        std::collections::BTreeSet::from(["/v1/metrics", "/v1/traces"].map(str::to_owned))
    );
    span_named(&collector.spans(), "GET /healthz");
    assert_eq!(lines_with(&ended.stdout, &["HTTP request", "route=\"/healthz\""]).len(), 1);
}

const ADMIN_EMAIL: &str = "the-admin@example.com";
const WRONG_PASSWORD: &str = "the-wrong-password-of-the-admin";
const NEW_PASSWORD: &str = "the-new-password-of-the-admin";

fn contains_totp_code(text: &str, codes: [&str; 2]) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|word| codes.contains(&word))
}

#[test]
fn totp_codes_are_detected_as_values_in_telemetry() {
    let codes = ["578908", "012345"];
    let metadata = "20:21:04.578908Z trace_id=4bf92f3577b34da6a3ce929d0e012345";
    assert!(!contains_totp_code(metadata, codes));
    assert!(contains_totp_code("totp_code=\"578908\"", codes));
    assert!(contains_totp_code("received code 012345", codes));
}

#[tokio::test]
async fn no_admin_password_token_or_email_is_exported_or_written() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()), ("RUST_LOG", "trace")];
    let test_database = database::testing::test_database().await;
    let name = "no_admin_secret";
    let made = crate::admin::run(
        name,
        test_database.url(),
        crate::admin::KEYS,
        &format!("{ADMIN_EMAIL}\n"),
    )
    .await;
    assert!(made.status.success(), "{made:?}");
    let stdout = String::from_utf8(made.stdout).unwrap();
    let password = stdout.lines().find_map(|line| line.strip_prefix("password: ")).unwrap();
    let booted = crate::booted::Booted::start(name, test_database.url(), &environment).await;
    let mut client = crate::admin::AdminClient::connect(format!("http://{}", booted.admin_address))
        .await
        .unwrap();

    for (email, password) in [(ADMIN_EMAIL, WRONG_PASSWORD), ("someone-else@example.com", password)]
    {
        let refused = crate::admin::sign_in(&mut client, email, password).await.err().unwrap();
        assert_eq!(refused.code(), tonic::Code::Unauthenticated);
    }
    let token =
        crate::admin::sign_in(&mut client, ADMIN_EMAIL, password).await.unwrap().session_token;
    let refused = client
        .who_am_i(crate::admin::with_token(crate::admin_proto::WhoAmIRequest {}, &token))
        .await;
    assert_eq!(refused.err().unwrap().code(), tonic::Code::PermissionDenied);
    let change = crate::admin_proto::ChangePasswordRequest {
        current_password: password.to_owned(),
        new_password: NEW_PASSWORD.to_owned(),
        second_factor: Some(crate::admin_proto::change_password_request::SecondFactor::None(())),
    };
    client.change_password(crate::admin::with_token(change, &token)).await.unwrap();
    client
        .who_am_i(crate::admin::with_token(crate::admin_proto::WhoAmIRequest {}, &token))
        .await
        .unwrap();
    let enrol = crate::admin::with_token(crate::admin_proto::EnrolTotpRequest {}, &token);
    let uri = client.enrol_totp(enrol).await.unwrap().into_inner().otpauth_uri;
    let secret = totp::testing::secret_of_uri(&uri);
    let (_, base32) = uri.split_once("secret=").unwrap();
    let base32 = base32.split('&').next().unwrap().to_owned();
    #[expect(clippy::disallowed_methods, reason = "the server's wall clock, as an app reads it")]
    let now = time::OffsetDateTime::now_utc();
    let step = totp::Step::at(now.unix_timestamp()).unwrap();
    let confirming = totp::testing::code_text(&secret, step);
    let confirm = crate::admin_proto::ConfirmTotpRequest {
        password: NEW_PASSWORD.to_owned(),
        totp_code: confirming.clone(),
    };
    let codes =
        client.confirm_totp(crate::admin::with_token(confirm, &token)).await.unwrap().into_inner();
    let signing_in = totp::testing::code_text(&secret, totp::Step::new(step.get() + 1));
    let request = crate::admin_proto::SignInRequest {
        email: ADMIN_EMAIL.to_owned(),
        password: NEW_PASSWORD.to_owned(),
        second_factor: Some(crate::admin_proto::sign_in_request::SecondFactor::TotpCode(
            signing_in.clone(),
        )),
    };
    let totp_token = client.sign_in(request).await.unwrap().into_inner().session_token;
    let proven = crate::admin_proto::PasswordProof {
        password: NEW_PASSWORD.to_owned(),
        second_factor: Some(crate::admin_proto::password_proof::SecondFactor::RecoveryCode(
            codes.recovery_codes[0].clone(),
        )),
    };
    let remove = crate::admin_proto::RemoveTotpRequest {
        proof: Some(crate::admin_proto::StepUpProof {
            by: Some(crate::admin_proto::step_up_proof::By::Password(proven)),
        }),
    };
    client.remove_totp(crate::admin::with_token(remove, &totp_token)).await.unwrap();
    let sign_out = crate::admin::with_token(crate::admin_proto::SignOutRequest {}, &totp_token);
    client.sign_out(sign_out).await.unwrap();
    let ended = booted.terminate().await;

    ended.well();
    let mut secrets =
        vec![ADMIN_EMAIL, "someone-else", password, WRONG_PASSWORD, NEW_PASSWORD, &token];
    secrets.extend([uri.as_str(), &base32, &totp_token]);
    secrets.extend(codes.recovery_codes.iter().map(String::as_str));
    let totp_codes = [confirming.as_str(), signing_in.as_str()];
    let assert_redacted = |text: &str, output: &str| {
        for secret in &secrets {
            assert!(!text.contains(secret), "admin secret in {output}");
        }
        assert!(!contains_totp_code(text, totp_codes), "TOTP code in {output}");
    };
    assert_redacted(&ended.stdout, "stdout");
    let requests = collector.spans();
    let methods: std::collections::BTreeSet<_> = requests
        .iter()
        .filter(|(_, span)| span.name.starts_with("garimpo.admin.v1.AdminService/"))
        .map(|(_, span)| span.name.clone())
        .collect();
    assert_eq!(methods.len(), 7, "{methods:?}");
    for export in collector.exports() {
        let bytes = String::from_utf8_lossy(&export.bytes);
        assert_redacted(&bytes, &export.path);
        if totp_codes.iter().any(|code| bytes.contains(code)) {
            assert!(
                !contains_totp_code(&export.decoded_fields(), totp_codes),
                "TOTP code in {}",
                export.path
            );
        }
    }
}

#[tokio::test]
async fn each_served_pool_exports_its_own_metrics() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str())];
    let test_database = database::testing::test_database().await;
    let switcher = database::testing::Switcher::new(test_database.url()).await.unwrap();
    switcher.on(&["prune-cron-runs"]).await.unwrap();
    let booted = crate::booted::Booted::start(
        "each_served_pool_exports_its_own_metrics",
        test_database.url(),
        &environment,
    )
    .await;

    let mut admin = crate::admin::AdminClient::connect(format!("http://{}", booted.admin_address))
        .await
        .unwrap();
    let refused = crate::admin::sign_in(&mut admin, "missing@example.com", "wrong-password-1")
        .await
        .err()
        .unwrap();
    assert_eq!(refused.code(), tonic::Code::Unauthenticated);
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let active_pools = "SELECT count(DISTINCT application_name) FROM pg_stat_activity
                        WHERE datname = current_database()
                          AND application_name IN ('admin', 'crons', 'outbox', 'public')";
    tokio::time::timeout(crate::WAIT_MAX, async {
        while client.query_one(active_pools, &[]).await.unwrap().get::<_, i64>(0) < 4 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    booted.terminate().await.well();

    let metrics = collector.metrics();
    let wait_pools: std::collections::BTreeSet<String> =
        histogram_points(&metrics, "db.client.connection.wait_time")
            .into_iter()
            .filter_map(|point| attribute(&point, "db.client.connection.pool.name"))
            .collect();
    let expected =
        std::collections::BTreeSet::from(["admin", "crons", "outbox", "public"].map(str::to_owned));
    assert_eq!(wait_pools, expected);

    let count_pools: std::collections::BTreeSet<String> = metrics
        .iter()
        .filter(|(_, metric)| metric.name == "db.client.connection.count")
        .filter_map(|(_, metric)| match &metric.data {
            Some(opentelemetry_proto::tonic::metrics::v1::metric::Data::Sum(sum)) => Some(sum),
            _ => None,
        })
        .flat_map(|sum| &sum.data_points)
        .filter_map(|point| attribute(&point.attributes, "db.client.connection.pool.name"))
        .collect();
    assert_eq!(count_pools, expected);
}

fn otlp_counter_points(
    metrics: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::metrics::v1::Metric,
    )],
    name: &str,
) -> std::collections::BTreeMap<std::collections::BTreeMap<String, String>, i64> {
    let last = metrics.iter().rev().find(|(_, metric)| metric.name == name);
    let Some((_, metric)) = last else {
        panic!("{name}: {:?}", metrics.iter().map(|(_, metric)| &metric.name).collect::<Vec<_>>());
    };
    let Some(opentelemetry_proto::tonic::metrics::v1::metric::Data::Sum(sum)) = &metric.data else {
        panic!("{name}: {:?}", metric.data);
    };
    sum.data_points
        .iter()
        .map(|point| {
            let attrs = point
                .attributes
                .iter()
                .filter_map(|kv| Some((kv.key.clone(), crate::collector::text(kv.value.as_ref()?))))
                .collect();
            let value = match point.value {
                Some(opentelemetry_proto::tonic::metrics::v1::number_data_point::Value::AsInt(
                    v,
                )) => v,
                other => panic!("{name}: unexpected point value {other:?}"),
            };
            (attrs, value)
        })
        .collect()
}

fn otlp_histogram_points(
    metrics: &[(
        opentelemetry_proto::tonic::resource::v1::Resource,
        opentelemetry_proto::tonic::metrics::v1::Metric,
    )],
    name: &str,
    buckets: &[f64],
) -> std::collections::BTreeMap<std::collections::BTreeMap<String, String>, (u64, f64)> {
    let last = metrics.iter().rev().find(|(_, metric)| metric.name == name);
    let Some((_, metric)) = last else {
        panic!("{name}: {:?}", metrics.iter().map(|(_, metric)| &metric.name).collect::<Vec<_>>());
    };
    let Some(opentelemetry_proto::tonic::metrics::v1::metric::Data::Histogram(histogram)) =
        &metric.data
    else {
        panic!("{name}: {:?}", metric.data);
    };
    histogram
        .data_points
        .iter()
        .map(|point| {
            assert_eq!(point.explicit_bounds, buckets, "{name}");
            let attrs = point
                .attributes
                .iter()
                .filter_map(|kv| Some((kv.key.clone(), crate::collector::text(kv.value.as_ref()?))))
                .collect();
            (attrs, (point.count, point.sum.unwrap_or_default()))
        })
        .collect()
}

fn bearer_rpc<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.metadata_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request
}

fn otlp_attrs(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
}

#[tokio::test]
async fn worker_stats_travel_over_grpc_and_export_over_otlp() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let test_database = database::testing::test_database().await;
    let name = "worker_stats_travel_over_grpc";
    let granter =
        crate::admin::run(name, test_database.url(), crate::admin::KEYS, "granter@example.com\n")
            .await;
    let operator =
        crate::admin::run(name, test_database.url(), crate::admin::KEYS, "operator@example.com\n")
            .await;
    assert!(granter.status.success(), "{granter:?}");
    assert!(operator.status.success(), "{operator:?}");
    let granter = String::from_utf8(granter.stdout).unwrap();
    let operator = String::from_utf8(operator.stdout).unwrap();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str())];
    let mut booted = crate::booted::Booted::start(name, test_database.url(), &environment).await;

    let admin_channel =
        tonic::transport::Endpoint::from_shared(format!("http://{}", booted.admin_address))
            .unwrap()
            .connect()
            .await
            .unwrap();
    let mut admin =
        crate::admin_proto::admin_service_client::AdminServiceClient::new(admin_channel.clone());
    let granter_token =
        crate::admin::token_after_password_change(&mut admin, "granter@example.com", &granter)
            .await;
    let admin_token =
        crate::admin::token_after_password_change(&mut admin, "operator@example.com", &operator)
            .await;
    let operator_public_id = crate::admin::shown(&operator, "public id").to_owned();
    for method in [
        "/garimpo.v1.ControlService/CreatePairingToken",
        "/garimpo.v1.ControlService/UpsertProject",
        "/garimpo.v1.ControlService/TriggerRun",
    ] {
        let proof = crate::admin_proto::PasswordProof {
            password: crate::admin::CHANGED_PASSWORD.to_owned(),
            second_factor: Some(crate::admin_proto::password_proof::SecondFactor::None(())),
        };
        let grant = crate::admin_proto::GrantPermissionRequest {
            public_id: operator_public_id.clone(),
            method: method.to_owned(),
            expiry: Some(crate::admin_proto::grant_permission_request::Expiry::Never(())),
            proof: Some(crate::admin_proto::StepUpProof {
                by: Some(crate::admin_proto::step_up_proof::By::Password(proof)),
            }),
        };
        admin.grant_permission(bearer_rpc(grant, &granter_token)).await.unwrap();
    }

    let channel = booted.channel().await;
    let mut control =
        crate::proto::control_service_client::ControlServiceClient::new(admin_channel);
    let mut worker_client = crate::proto::worker_service_client::WorkerServiceClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_rpc(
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
            name: "desktop-1".to_owned(),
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
        .upsert_project(bearer_rpc(
            crate::proto::UpsertProjectRequest {
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: 107_001,
                installation_id: 107_002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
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

    let new_job = |name: &str| crate::proto::NewJobInput {
        name: name.to_owned(),
        kind: Some(crate::proto::JobKindInput {
            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
        }),
        depends_on: Vec::new(),
        required_arch: Some(crate::proto::WorkerArchInput {
            arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
        }),
        required_labels: vec!["nix".to_owned()],
        spec_json: "{}".to_owned(),
        max_attempts: Some(1),
        reuse_key: None,
    };
    let triggered = control
        .trigger_run(bearer_rpc(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![new_job("nix-check"), new_job("legacy-check")],
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(triggered.jobs.len(), 2);

    let first = worker_client
        .lease_job(bearer_rpc(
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
    let first_job_id = first.job.unwrap().id;
    worker_client
        .renew_lease(bearer_rpc(
            crate::proto::RenewLeaseRequest {
                job_id: first_job_id,
                lease_id: first.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();
    let stats = crate::proto::JobExecutionStats {
        nix_builds: Some(crate::proto::NixBuildCounts { built: 1, cached: 3 }),
        eval_cache_status: Some(crate::proto::EvalCacheStatusCounts {
            local: 2,
            cached: 1,
            not_built: 1,
            unknown: 0,
        }),
        checkout_duration: Some(prost_types::Duration { seconds: 1, nanos: 500_000_000 }),
        eval_duration: Some(prost_types::Duration { seconds: 2, nanos: 250_000_000 }),
        build_duration: Some(prost_types::Duration { seconds: 18, nanos: 0 }),
        upload_duration: Some(prost_types::Duration { seconds: 0, nanos: 750_000_000 }),
        log_bytes_lost: Some(512),
        root_flake_has_x86_64_linux_checks: None,
        resources: None,
    };
    worker_client
        .complete_job(bearer_rpc(
            crate::proto::CompleteJobRequest {
                job_id: first_job_id,
                lease_id: first.lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: Some(stats),
                summary_json: None,
            },
            &bearer,
        ))
        .await
        .unwrap();

    let second = worker_client
        .lease_job(bearer_rpc(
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
    let second_job_id = second.job.unwrap().id;
    worker_client
        .renew_lease(bearer_rpc(
            crate::proto::RenewLeaseRequest {
                job_id: second_job_id,
                lease_id: second.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();
    let second_done = worker_client
        .complete_job(bearer_rpc(
            crate::proto::CompleteJobRequest {
                job_id: second_job_id,
                lease_id: second.lease_id,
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
    assert_eq!(second_done.run.unwrap().state, i32::from(crate::proto::RunState::Succeeded));

    booted.terminate().await.well();

    let metrics = collector.metrics();
    assert_eq!(
        otlp_counter_points(&metrics, features::metrics::WORKER_NIX_BUILDS),
        std::collections::BTreeMap::from([
            (
                otlp_attrs(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
                    (features::metrics::ATTR_NIX_BUILD_RESULT, "built"),
                ]),
                1,
            ),
            (
                otlp_attrs(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
                    (features::metrics::ATTR_NIX_BUILD_RESULT, "cached"),
                ]),
                3,
            ),
        ])
    );
    assert_eq!(
        otlp_counter_points(&metrics, features::metrics::WORKER_EVAL_CACHE),
        std::collections::BTreeMap::from([
            (
                otlp_attrs(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
                    (features::metrics::ATTR_EVAL_CACHE_STATUS, "local"),
                ]),
                2,
            ),
            (
                otlp_attrs(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
                    (features::metrics::ATTR_EVAL_CACHE_STATUS, "cached"),
                ]),
                1,
            ),
            (
                otlp_attrs(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
                    (features::metrics::ATTR_EVAL_CACHE_STATUS, "not_built"),
                ]),
                1,
            ),
        ])
    );
    let phases = otlp_histogram_points(
        &metrics,
        features::metrics::WORKER_PHASE_DURATION,
        &features::metrics::WORKER_PHASE_DURATION_BUCKETS,
    );
    assert_eq!(phases.len(), 4);
    for (phase, expected_secs) in
        [("checkout", 1.5), ("eval", 2.25), ("build", 18.0), ("upload", 0.75)]
    {
        let key = otlp_attrs(&[
            (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            (features::metrics::ATTR_WORKER_PHASE, phase),
        ]);
        let (count, sum) = phases.get(&key).unwrap();
        assert_eq!(*count, 1, "{phase}");
        assert!((*sum - expected_secs).abs() < 1e-6, "{phase}: {sum} != {expected_secs}");
    }
    assert_eq!(
        otlp_counter_points(&metrics, features::metrics::WORKER_LOG_BYTES_LOST),
        std::collections::BTreeMap::from([(
            otlp_attrs(&[
                (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            ]),
            512,
        )])
    );
}

#[tokio::test]
async fn report_run_flake_checks_rpc_persists_once_and_surfaces_in_list_projects() {
    let test_database = database::testing::test_database().await;
    let name = "report_run_flake_checks_rpc_persists_once_and_surfaces_in_list_projects";
    let granter =
        crate::admin::run(name, test_database.url(), crate::admin::KEYS, "granter@example.com\n")
            .await;
    let operator =
        crate::admin::run(name, test_database.url(), crate::admin::KEYS, "operator@example.com\n")
            .await;
    assert!(granter.status.success(), "{granter:?}");
    assert!(operator.status.success(), "{operator:?}");
    let granter = String::from_utf8(granter.stdout).unwrap();
    let operator = String::from_utf8(operator.stdout).unwrap();
    let mut booted = crate::booted::Booted::start(name, test_database.url(), &[]).await;

    let admin_channel =
        tonic::transport::Endpoint::from_shared(format!("http://{}", booted.admin_address))
            .unwrap()
            .connect()
            .await
            .unwrap();
    let mut admin =
        crate::admin_proto::admin_service_client::AdminServiceClient::new(admin_channel.clone());
    let granter_token =
        crate::admin::token_after_password_change(&mut admin, "granter@example.com", &granter)
            .await;
    let admin_token =
        crate::admin::token_after_password_change(&mut admin, "operator@example.com", &operator)
            .await;
    let operator_public_id = crate::admin::shown(&operator, "public id").to_owned();
    for method in [
        "/garimpo.v1.ControlService/CreatePairingToken",
        "/garimpo.v1.ControlService/UpsertProject",
        "/garimpo.v1.ControlService/TriggerRun",
        "/garimpo.v1.ControlService/ListProjects",
        "/garimpo.v1.ControlService/GetRun",
    ] {
        let proof = crate::admin_proto::PasswordProof {
            password: crate::admin::CHANGED_PASSWORD.to_owned(),
            second_factor: Some(crate::admin_proto::password_proof::SecondFactor::None(())),
        };
        let grant = crate::admin_proto::GrantPermissionRequest {
            public_id: operator_public_id.clone(),
            method: method.to_owned(),
            expiry: Some(crate::admin_proto::grant_permission_request::Expiry::Never(())),
            proof: Some(crate::admin_proto::StepUpProof {
                by: Some(crate::admin_proto::step_up_proof::By::Password(proof)),
            }),
        };
        admin.grant_permission(bearer_rpc(grant, &granter_token)).await.unwrap();
    }

    let channel = booted.channel().await;
    let mut control =
        crate::proto::control_service_client::ControlServiceClient::new(admin_channel);
    let mut worker_client = crate::proto::worker_service_client::WorkerServiceClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_rpc(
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
            name: "flake-worker-1".to_owned(),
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
                nix_eval_jobs: false,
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
        .upsert_project(bearer_rpc(
            crate::proto::UpsertProjectRequest {
                slug: "flake-rpc".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "flake-rpc".to_owned(),
                github_repo_id: 207_001,
                installation_id: 207_002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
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

    let triggered = control
        .trigger_run(bearer_rpc(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "dddddddddddddddddddddddddddddddddddddddd".to_owned(),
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
                    required_labels: vec!["nix".to_owned()],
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
        .lease_job(bearer_rpc(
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
    worker_client
        .renew_lease(bearer_rpc(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id: leased.lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();
    let completed = worker_client
        .complete_job(bearer_rpc(
            crate::proto::CompleteJobRequest {
                job_id,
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
        .unwrap()
        .into_inner()
        .run
        .unwrap();

    let missing = worker_client
        .report_run_flake_checks(bearer_rpc(
            crate::proto::ReportRunFlakeChecksRequest {
                job_id,
                lease_id: leased.lease_id,
                root_flake_has_x86_64_linux_checks: None,
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(missing.code(), tonic::Code::InvalidArgument);

    let first_report = worker_client
        .report_run_flake_checks(bearer_rpc(
            crate::proto::ReportRunFlakeChecksRequest {
                job_id,
                lease_id: leased.lease_id,
                root_flake_has_x86_64_linux_checks: Some(false),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(first_report.updated);

    let duplicate_report = worker_client
        .report_run_flake_checks(bearer_rpc(
            crate::proto::ReportRunFlakeChecksRequest {
                job_id,
                lease_id: leased.lease_id,
                root_flake_has_x86_64_linux_checks: Some(true),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(!duplicate_report.updated);

    let listed = control
        .list_projects(bearer_rpc(
            crate::proto::ListProjectsRequest { limit: Some(10) },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let found = listed.projects.into_iter().find(|item| item.id == project.id).unwrap();
    assert_eq!(found.last_run_has_x86_64_linux_checks, Some(false));

    let fetched = control
        .get_run(bearer_rpc(crate::proto::GetRunRequest { run_id }, &admin_token))
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();
    assert_eq!(fetched.version, completed.version + 1);
    assert_eq!(fetched.root_flake_has_x86_64_linux_checks, Some(false));

    booted.terminate().await.well();
}

#[tokio::test]
async fn json_log_format_writes_structured_lines_and_ci_spans_carry_run_job_project() {
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let test_database = database::testing::test_database().await;
    let name = "json_log_format_and_ci_spans";
    let granter =
        crate::admin::run(name, test_database.url(), crate::admin::KEYS, "granter@example.com\n")
            .await;
    let operator =
        crate::admin::run(name, test_database.url(), crate::admin::KEYS, "operator@example.com\n")
            .await;
    assert!(granter.status.success(), "{granter:?}");
    assert!(operator.status.success(), "{operator:?}");
    let granter = String::from_utf8(granter.stdout).unwrap();
    let operator = String::from_utf8(operator.stdout).unwrap();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str()), ("LOG_FORMAT", "json")];
    let mut booted = crate::booted::Booted::start(name, test_database.url(), &environment).await;

    let admin_channel =
        tonic::transport::Endpoint::from_shared(format!("http://{}", booted.admin_address))
            .unwrap()
            .connect()
            .await
            .unwrap();
    let mut admin =
        crate::admin_proto::admin_service_client::AdminServiceClient::new(admin_channel.clone());
    let granter_token =
        crate::admin::token_after_password_change(&mut admin, "granter@example.com", &granter)
            .await;
    let admin_token =
        crate::admin::token_after_password_change(&mut admin, "operator@example.com", &operator)
            .await;
    let operator_public_id = crate::admin::shown(&operator, "public id").to_owned();
    for method in [
        "/garimpo.v1.ControlService/CreatePairingToken",
        "/garimpo.v1.ControlService/UpsertProject",
        "/garimpo.v1.ControlService/TriggerRun",
    ] {
        let proof = crate::admin_proto::PasswordProof {
            password: crate::admin::CHANGED_PASSWORD.to_owned(),
            second_factor: Some(crate::admin_proto::password_proof::SecondFactor::None(())),
        };
        let grant = crate::admin_proto::GrantPermissionRequest {
            public_id: operator_public_id.clone(),
            method: method.to_owned(),
            expiry: Some(crate::admin_proto::grant_permission_request::Expiry::Never(())),
            proof: Some(crate::admin_proto::StepUpProof {
                by: Some(crate::admin_proto::step_up_proof::By::Password(proof)),
            }),
        };
        admin.grant_permission(bearer_rpc(grant, &granter_token)).await.unwrap();
    }

    let channel = booted.channel().await;
    let trace_id = "0123456789abcdef0123456789abcdef";
    let parent_id = "0123456789abcdef";
    health_check(channel.clone(), Some(&traceparent(trace_id, parent_id))).await;

    let mut control =
        crate::proto::control_service_client::ControlServiceClient::new(admin_channel);
    let mut worker_client = crate::proto::worker_service_client::WorkerServiceClient::new(channel);

    let issued = control
        .create_pairing_token(bearer_rpc(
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
            name: "json-worker".to_owned(),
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
                nix_eval_jobs: false,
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

    let project = control
        .upsert_project(bearer_rpc(
            crate::proto::UpsertProjectRequest {
                slug: "garimpo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "garimpo".to_owned(),
                github_repo_id: 108_001,
                installation_id: 108_002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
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

    let triggered = control
        .trigger_run(bearer_rpc(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: "cccccccccccccccccccccccccccccccccccccccc".to_owned(),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![crate::proto::NewJobInput {
                    name: "check".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["nix".to_owned()],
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

    let assignment = worker_client
        .lease_job(bearer_rpc(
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
    worker_client
        .renew_lease(bearer_rpc(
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
        .complete_job(bearer_rpc(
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

    let ended = booted.terminate().await;
    let lines: Vec<serde_json::Value> = ended
        .stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("{error}: {line}")))
        .collect();
    assert!(!lines.is_empty(), "expected JSON log lines on stdout");
    for line in &lines {
        assert!(line["level"].is_string(), "{line}");
        assert!(line["target"].is_string(), "{line}");
        assert!(line["message"].is_string(), "{line}");
        assert!(line["timestamp"].is_string(), "{line}");
    }
    let health_line = lines.iter().find(|line| line["trace_id"] == trace_id);
    assert!(health_line.is_some(), "expected log line with trace_id {trace_id}: {lines:?}");

    let spans = collector.spans();
    let run_id_text = run_id.to_string();
    let job_id_text = job_id.to_string();
    for name in ["trigger_run", "lease_job", "renew_lease", "complete_job"] {
        let span = span_named(&spans, name);
        assert_eq!(attribute(&span.attributes, "run_id").as_deref(), Some(run_id_text.as_str()));
        assert_eq!(attribute(&span.attributes, "job_id").as_deref(), Some(job_id_text.as_str()));
        assert_eq!(attribute(&span.attributes, "project").as_deref(), Some("garimpo"));
    }
}
