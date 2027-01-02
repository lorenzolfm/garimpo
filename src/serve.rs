use prost::Message as _;

mod limit;

const CLIENT_CONNECTIONS_MAX: usize = 512;

const CLIENT_WAIT_MAX: std::time::Duration = std::time::Duration::from_secs(10);

const HTTP2_KEEPALIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

const HTTP2_KEEPALIVE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

const _: () = assert!(CLIENT_WAIT_MAX.as_nanos() < crate::shutdown::WAIT_MIN.as_nanos());
const _: () = assert!(!HTTP2_KEEPALIVE_INTERVAL.is_zero());
const _: () = assert!(!HTTP2_KEEPALIVE_TIMEOUT.is_zero());
const _: () = assert!(
    HTTP2_KEEPALIVE_INTERVAL.as_nanos() + HTTP2_KEEPALIVE_TIMEOUT.as_nanos()
        < crate::shutdown::WAIT_MIN.as_nanos()
);

fn methods(reflected: &[&'static [u8]]) -> Vec<String> {
    let mut methods = Vec::new();
    let all = reflected.iter().copied().chain([tonic_reflection::pb::v1::FILE_DESCRIPTOR_SET]);
    for descriptors in all {
        for (service_name, service) in services(descriptors) {
            let named =
                service.method.iter().map(|method| format!("{service_name}/{}", method.name()));
            methods.extend(named);
        }
    }
    methods
}

fn services(descriptors: &'static [u8]) -> Vec<(String, prost_types::ServiceDescriptorProto)> {
    #[expect(clippy::expect_used, reason = "the descriptors that the build embeds decode")]
    let set = prost_types::FileDescriptorSet::decode(descriptors)
        .expect("the descriptors that the build embeds decode");
    let mut services = Vec::new();
    for file in set.file {
        let package = file.package().to_owned();
        services.extend(file.service.into_iter().map(|service| {
            let name = format!("{package}.{}", service.name());
            (name, service)
        }));
    }
    services
}

fn names(services: &[String]) -> impl Iterator<Item = &str> {
    [""].into_iter().chain(services.iter().map(String::as_str))
}

pub(crate) struct DrainedListeners {
    pub(crate) grpc: tokio::net::TcpListener,
    pub(crate) admin_grpc: tokio::net::TcpListener,
    pub(crate) rest: tokio::net::TcpListener,
}

#[must_use = "dropping the drain begins it"]
pub(crate) fn spawn_drained(
    tasks: &mut stop::Tasks,
    listeners: DrainedListeners,
    state: handlers::state::AppState,
    admin: handlers::grpc::admin::AdminState<garimpo::cron::Schedule>,
) -> (stop::Draining, stop::Drain) {
    let DrainedListeners { grpc, admin_grpc, rest } = listeners;
    let (draining, drain) = stop::Draining::within(tasks);
    let (grpc_state, grpc_draining) = (state.clone(), draining.clone());
    tasks.spawn("gRPC", |stop| crate::serve::grpc(grpc, grpc_state, grpc_draining, stop));
    let admin_draining = draining.clone();
    tasks.spawn("admin gRPC", |stop| {
        crate::serve::admin_grpc(admin_grpc, admin, admin_draining, stop.closed())
    });
    let rest_draining = draining.clone();
    tasks.spawn("REST", |stop| crate::serve::rest(rest, state, rest_draining, stop.closed()));
    (draining, drain)
}

async fn grpc(
    listener: tokio::net::TcpListener,
    state: handlers::state::AppState,
    draining: stop::Draining,
    stop: stop::Stop,
) -> Result<(), stop::Error> {
    let routes = Port::Control(handlers::grpc::routes(state, stop.clone()));
    serve_routes(listener, routes, draining, stop.closed()).await
}

pub(crate) async fn admin_grpc(
    listener: tokio::net::TcpListener,
    state: handlers::grpc::admin::AdminState<garimpo::cron::Schedule>,
    draining: stop::Draining,
    shutdown: impl Future<Output = ()>,
) -> Result<(), stop::Error> {
    handlers::grpc::admin::routes(state)
        .serve_with(|routes| serve_routes(listener, Port::Admin(routes), draining, shutdown))
        .await
}

enum Port {
    Control(handlers::grpc::ControlRoutes),
    Admin(tonic::service::Routes),
}

async fn serve_routes(
    listener: tokio::net::TcpListener,
    port: Port,
    draining: stop::Draining,
    shutdown: impl Future<Output = ()>,
) -> Result<(), stop::Error> {
    let (descriptors, streams_per_connection_max) = match &port {
        Port::Control(_) => (handlers::proto::FILE_DESCRIPTOR_SET, None),
        Port::Admin(_) => (
            handlers::proto::admin::FILE_DESCRIPTOR_SET,
            Some(handlers::grpc::admin::STREAMS_PER_CONNECTION_MAX),
        ),
    };
    let reflected = [descriptors, tonic_health::pb::FILE_DESCRIPTOR_SET];
    let service_names: Vec<_> = services(descriptors).into_iter().map(|(name, _)| name).collect();
    assert!(!service_names.is_empty(), "the protos define this project's services");
    let mut reporter = tonic_health::server::HealthReporter::new();
    for name in &service_names {
        reporter.set_service_status(name, tonic_health::ServingStatus::Serving).await;
    }
    let health_service = tonic_health::pb::health_server::HealthServer::new(
        tonic_health::server::HealthService::from_health_reporter(reporter.clone()),
    );
    let shutdown = async move {
        draining.begun().await;
        for name in names(&service_names) {
            reporter.set_service_status(name, tonic_health::ServingStatus::NotServing).await;
        }
        shutdown.await;
        for name in names(&service_names) {
            reporter.clear_service_status(name).await;
        }
    };

    let mut reflection = tonic_reflection::server::Builder::configure();
    for descriptors in reflected {
        reflection = reflection.register_encoded_file_descriptor_set(descriptors);
    }
    let reflection = reflection.build_v1()?;
    let routes = match port {
        Port::Control(routes) => routes.finish(
            tonic::service::Routes::new(health_service).add_service(reflection),
            CLIENT_WAIT_MAX,
        ),
        Port::Admin(routes) => routes.add_service(health_service).add_service(reflection),
    };

    let incoming = tonic::transport::server::TcpIncoming::from(listener).with_nodelay(Some(true));

    tonic::transport::Server::builder()
        .http2_adaptive_window(Some(true))
        .http2_keepalive_interval(Some(HTTP2_KEEPALIVE_INTERVAL))
        .http2_keepalive_timeout(Some(HTTP2_KEEPALIVE_TIMEOUT))
        .max_concurrent_streams(streams_per_connection_max.map(std::num::NonZeroU32::get))
        .layer(telemetry::Requests::grpc(&telemetry::meter(), methods(&reflected)))
        .layer(AttachPeerAddress)
        .add_routes(routes)
        .serve_with_incoming_shutdown(incoming, shutdown)
        .await?;

    Ok(())
}

#[derive(Clone, Copy)]
struct AttachPeerAddress;

impl<S> tower::Layer<S> for AttachPeerAddress {
    type Service = WithPeerAddress<S>;

    fn layer(&self, inner: S) -> Self::Service {
        WithPeerAddress { inner }
    }
}

#[derive(Clone)]
struct WithPeerAddress<S> {
    inner: S,
}

impl<S, B> tower::Service<axum::http::Request<B>> for WithPeerAddress<S>
where
    S: tower::Service<axum::http::Request<B>>,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = S::Future;

    fn poll_ready(
        &mut self,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(context)
    }

    fn call(&mut self, mut request: axum::http::Request<B>) -> Self::Future {
        if let Some(peer) = request
            .extensions()
            .get::<tonic::transport::server::TcpConnectInfo>()
            .and_then(tonic::transport::server::TcpConnectInfo::remote_addr)
        {
            request.extensions_mut().insert(handlers::grpc::admin::PeerAddress(peer.ip()));
        }
        self.inner.call(request)
    }
}

async fn rest(
    listener: tokio::net::TcpListener,
    state: handlers::state::AppState,
    draining: stop::Draining,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), stop::Error> {
    let listener =
        crate::serve::limit::Limited::new(listener, CLIENT_CONNECTIONS_MAX, CLIENT_WAIT_MAX);
    let router = handlers::rest::router_with::<crate::serve::limit::Serving>(state, draining);
    serve_on(listener, router, shutdown).await
}

pub(crate) async fn webhook(
    listener: tokio::net::TcpListener,
    state: handlers::rest::webhook::WebhookState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), stop::Error> {
    let listener =
        crate::serve::limit::Limited::new(listener, CLIENT_CONNECTIONS_MAX, CLIENT_WAIT_MAX);
    let router = handlers::rest::webhook::router_with::<crate::serve::limit::Serving>(state);
    serve_on(listener, router, shutdown).await
}

pub(crate) async fn mcp(
    listener: tokio::net::TcpListener,
    state: handlers::mcp::McpState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), stop::Error> {
    let listener =
        crate::serve::limit::Limited::new(listener, CLIENT_CONNECTIONS_MAX, CLIENT_WAIT_MAX);
    let router = handlers::mcp::router_with::<crate::serve::limit::Serving>(state);
    serve_on(listener, router, shutdown).await
}

pub(crate) async fn cache(
    listener: tokio::net::TcpListener,
    state: handlers::rest::cache::CacheState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), stop::Error> {
    let listener =
        crate::serve::limit::Limited::new(listener, CLIENT_CONNECTIONS_MAX, CLIENT_WAIT_MAX);
    let router = handlers::rest::cache::router_with::<crate::serve::limit::Serving>(state);
    serve_on(listener, router, shutdown).await
}

struct PerConnection {
    router: handlers::rest::Served<crate::serve::limit::Serving>,
}

impl tower::Service<axum::serve::IncomingStream<'_, crate::serve::limit::Limited>>
    for PerConnection
{
    type Response = handlers::rest::Connection<crate::serve::limit::Serving>;
    type Error = std::convert::Infallible;
    type Future = std::future::Ready<Result<Self::Response, Self::Error>>;

    fn poll_ready(
        &mut self,
        _context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn call(
        &mut self,
        stream: axum::serve::IncomingStream<'_, crate::serve::limit::Limited>,
    ) -> Self::Future {
        std::future::ready(Ok(self.router.for_connection(stream.io().serving())))
    }
}

async fn serve_on(
    listener: crate::serve::limit::Limited,
    router: handlers::rest::Served<crate::serve::limit::Serving>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), stop::Error> {
    axum::serve(listener, PerConnection { router }).with_graceful_shutdown(shutdown).await?;
    Ok(())
}

#[cfg(test)]
mod admin_tests;
#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod ci_tests;
#[cfg(test)]
mod drain_tests;
#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod github_tests;
#[cfg(test)]
mod inbox_item_tests;
#[cfg(test)]
mod inbox_mcp_tests;
#[cfg(test)]
mod inbox_tests;
#[cfg(test)]
mod log_upload_tests;
#[cfg(test)]
mod mcp_tests;
#[cfg(test)]
#[cfg(target_os = "linux")]
mod prepare_tests;
#[cfg(test)]
mod rest_tests;
#[cfg(test)]
mod schedules_tests;
