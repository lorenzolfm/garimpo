use http_body_util::BodyExt as _;
use rustls_pki_types::pem::PemObject as _;
use std::io::Read as _;

pub const DEFAULT_SERVICE_ACCOUNT_DIR: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
pub const DEFAULT_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const RESPONSE_BODY_MAX_BYTES: usize = 8 * 1024 * 1024;
const CA_CERT_PEM_BYTES_MAX: usize = 1024 * 1024;
const CA_CERTS_MAX: usize = 128;
const TOKEN_BYTES_MAX: usize = 64 * 1024;
const NAMESPACE_BYTES_MAX: usize = 256;
const API_ERROR_BODY_BYTES_MAX: usize = 4_096;
const JOB_CONDITIONS_MAX: usize = 64;
const JOB_PODS_MAX: usize = 64;
const POD_CONTAINERS_MAX: usize = 32;
const ACTIVE_JOBS_LIST_MAX: usize = 1_024;
const POD_CONDITIONS_MAX: usize = 32;
const NORMAL_WAITING_REASONS: [&str; 2] = ["ContainerCreating", "PodInitializing"];
const DEADLINE_EXCEEDED_REASON: &str = "DeadlineExceeded";
const ALREADY_EXISTS_REASON: &str = "AlreadyExists";
const POOL_IDLE_MAX: usize = 4;
const POOL_IDLE_TTL: std::time::Duration = std::time::Duration::from_secs(60);

const _: () = assert!(crate::spec::LOG_READ_MAX_BYTES <= RESPONSE_BODY_MAX_BYTES);
const _: () = assert!(CA_CERTS_MAX > 0);
const _: () = assert!(TOKEN_BYTES_MAX > 0);
const _: () = assert!(NAMESPACE_BYTES_MAX > 63);
const _: () = assert!(!DEFAULT_REQUEST_TIMEOUT.is_zero());
const _: () = assert!(POOL_IDLE_MAX > 0);
const _: () = assert!(!POOL_IDLE_TTL.is_zero());

#[derive(Clone)]
struct BearerToken(zeroize::Zeroizing<String>);

impl BearerToken {
    fn parse(raw: String) -> Result<Self, crate::error::RunnerError> {
        let wrapped = zeroize::Zeroizing::new(raw);
        if wrapped.is_empty() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "bearer_token",
                reason: "must not be empty".to_owned(),
            });
        }
        if wrapped.len() > TOKEN_BYTES_MAX {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "bearer_token",
                reason: format!("must be at most {TOKEN_BYTES_MAX} bytes"),
            });
        }
        if wrapped.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "bearer_token",
                reason: "must not contain whitespace or control characters".to_owned(),
            });
        }
        let header = zeroize::Zeroizing::new(format!("Bearer {}", wrapped.as_str()));
        if let Err(error) = http::header::HeaderValue::from_str(header.as_str()) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "bearer_token",
                reason: format!("invalid HTTP authorization header value: {error}"),
            });
        }
        assert!(header.starts_with("Bearer "));
        Ok(Self(header))
    }

    fn as_header_value(&self) -> &str {
        self.0.as_str()
    }
}

impl std::fmt::Debug for BearerToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("BearerToken([REDACTED])")
    }
}

#[derive(Clone)]
enum K8sTransport {
    #[cfg(feature = "testing")]
    Http,
    Https {
        server_name: rustls_pki_types::ServerName<'static>,
        tls: std::sync::Arc<rustls::ClientConfig>,
    },
}

impl K8sTransport {
    const fn is_tls(&self) -> bool {
        match self {
            Self::Https { .. } => true,
            #[cfg(feature = "testing")]
            Self::Http => false,
        }
    }
}

#[derive(Clone)]
struct K8sEndpoint {
    authority: String,
    transport: K8sTransport,
}

impl std::fmt::Debug for K8sEndpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("K8sEndpoint")
            .field("authority", &self.authority)
            .field("tls", &self.transport.is_tls())
            .finish()
    }
}

impl K8sEndpoint {
    fn parse_authority(host: &str, port: u16) -> Result<String, crate::error::RunnerError> {
        let Some(port) = std::num::NonZeroU16::new(port) else {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "port",
                reason: "must be non-zero".to_owned(),
            });
        };
        validate_host(host)?;
        let authority = format_authority(host, port);
        if let Err(error) = http::header::HeaderValue::from_str(&authority) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "host",
                reason: format!("invalid HTTP Host header '{authority}': {error}"),
            });
        }
        assert_ne!(authority, "");
        Ok(authority)
    }

    fn https(
        host: &str,
        port: u16,
        tls: std::sync::Arc<rustls::ClientConfig>,
    ) -> Result<Self, crate::error::RunnerError> {
        let authority = Self::parse_authority(host, port)?;
        let server_name =
            rustls_pki_types::ServerName::try_from(host.to_owned()).map_err(|error| {
                crate::error::RunnerError::Tls {
                    message: format!("invalid server name '{host}': {error}"),
                }
            })?;
        let endpoint = Self { authority, transport: K8sTransport::Https { server_name, tls } };
        assert!(endpoint.transport.is_tls());
        Ok(endpoint)
    }

    #[cfg(feature = "testing")]
    fn http(host: &str, port: u16) -> Result<Self, crate::error::RunnerError> {
        let authority = Self::parse_authority(host, port)?;
        let endpoint = Self { authority, transport: K8sTransport::Http };
        assert!(!endpoint.transport.is_tls());
        Ok(endpoint)
    }

    fn authority(&self) -> &str {
        self.authority.as_str()
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct PooledConnection {
    sender: hyper::client::conn::http1::SendRequest<http_body_util::Full<bytes::Bytes>>,
    _driver: AbortOnDrop,
    last_used: tokio::time::Instant,
}

#[derive(Clone)]
struct ConnectionPool(std::sync::Arc<tokio::sync::Mutex<Vec<PooledConnection>>>);

impl ConnectionPool {
    fn new() -> Self {
        Self(std::sync::Arc::new(tokio::sync::Mutex::new(Vec::with_capacity(POOL_IDLE_MAX))))
    }

    async fn checkout(&self) -> Option<PooledConnection> {
        self.checkout_at(tokio::time::Instant::now()).await
    }

    async fn checkout_at(&self, now: tokio::time::Instant) -> Option<PooledConnection> {
        let mut guard = self.0.lock().await;
        guard.retain(|conn| {
            now.saturating_duration_since(conn.last_used) < POOL_IDLE_TTL
                && !conn.sender.is_closed()
        });
        while let Some(conn) = guard.pop() {
            if conn.sender.is_ready() {
                return Some(conn);
            }
        }
        None
    }

    async fn checkin(&self, mut conn: PooledConnection, now: tokio::time::Instant) {
        if conn.sender.is_closed() || !conn.sender.is_ready() {
            return;
        }
        conn.last_used = now;
        let mut guard = self.0.lock().await;
        guard.retain(|entry| {
            now.saturating_duration_since(entry.last_used) < POOL_IDLE_TTL
                && !entry.sender.is_closed()
        });
        while guard.len() >= POOL_IDLE_MAX {
            drop(guard.remove(0));
        }
        guard.push(conn);
        assert!(guard.len() <= POOL_IDLE_MAX);
    }
}

impl std::fmt::Debug for ConnectionPool {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ConnectionPool(..)")
    }
}

#[derive(Clone, Debug)]
pub struct K8sClient {
    endpoint: K8sEndpoint,
    token: BearerToken,
    config: crate::k8s_manifest::K8sRunnerConfig,
    #[cfg(feature = "testing")]
    request_timeout: std::time::Duration,
    submit_lock: std::sync::Arc<tokio::sync::Mutex<()>>,
    pool: ConnectionPool,
    log_cache: crate::log_cache::TerminalLogCache,
}

impl K8sClient {
    pub fn in_cluster(
        config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        let host = read_k8s_env("KUBERNETES_SERVICE_HOST")?;
        let port_raw = read_k8s_env("KUBERNETES_SERVICE_PORT")?;
        let port =
            port_raw.parse::<u16>().map_err(|error| crate::error::RunnerError::InvalidConfig {
                field: "KUBERNETES_SERVICE_PORT",
                reason: format!("invalid port '{port_raw}': {error}"),
            })?;
        Self::from_service_account_dir(
            &host,
            port,
            std::path::Path::new(DEFAULT_SERVICE_ACCOUNT_DIR),
            config,
        )
    }

    pub fn from_service_account_dir(
        host: &str,
        port: u16,
        service_account_dir: &std::path::Path,
        mut config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        let token_path = service_account_dir.join("token");
        let token_bytes = zeroize::Zeroizing::new(read_bounded_file(
            &token_path,
            TOKEN_BYTES_MAX,
            "read service account token",
        )?);
        let token_text = std::str::from_utf8(token_bytes.as_slice()).map_err(|error| {
            crate::error::RunnerError::InvalidConfig {
                field: "token",
                reason: format!("service account token is not valid UTF-8: {error}"),
            }
        })?;
        let token = zeroize::Zeroizing::new(token_text.trim().to_owned());
        if token.is_empty() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "token",
                reason: "service account token file is empty".to_owned(),
            });
        }

        let ca_path = service_account_dir.join("ca.crt");
        let ca_pem =
            read_bounded_file(&ca_path, CA_CERT_PEM_BYTES_MAX, "read service account ca.crt")?;

        if config.namespace == crate::k8s_manifest::DEFAULT_NAMESPACE {
            let namespace_path = service_account_dir.join("namespace");
            match read_bounded_file(
                &namespace_path,
                NAMESPACE_BYTES_MAX,
                "read service account namespace",
            ) {
                Ok(bytes) => {
                    let raw = String::from_utf8(bytes).map_err(|error| {
                        crate::error::RunnerError::InvalidConfig {
                            field: "namespace",
                            reason: format!(
                                "service account namespace is not valid UTF-8: {error}"
                            ),
                        }
                    })?;
                    let namespace = raw.trim().to_owned();
                    if namespace.is_empty() {
                        return Err(crate::error::RunnerError::InvalidConfig {
                            field: "namespace",
                            reason: "service account namespace file is empty".to_owned(),
                        });
                    }
                    config.namespace = namespace;
                },
                Err(crate::error::RunnerError::Io { source, .. })
                    if source.kind() == std::io::ErrorKind::NotFound => {},
                Err(error) => return Err(error),
            }
        }

        Self::new_https(host, port, (*token).clone(), &ca_pem, config)
    }

    pub fn new_https(
        host: &str,
        port: u16,
        bearer_token: String,
        ca_cert_pem: &[u8],
        config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        config.validate()?;
        let token = BearerToken::parse(bearer_token)?;
        let tls_config = build_tls_config(ca_cert_pem)?;
        let endpoint = K8sEndpoint::https(host, port, std::sync::Arc::new(tls_config))?;
        Ok(Self {
            endpoint,
            token,
            config,
            #[cfg(feature = "testing")]
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            submit_lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            pool: ConnectionPool::new(),
            log_cache: crate::log_cache::TerminalLogCache::new(),
        })
    }

    #[cfg(feature = "testing")]
    pub fn new_http(
        host: &str,
        port: u16,
        bearer_token: String,
        config: crate::k8s_manifest::K8sRunnerConfig,
    ) -> Result<Self, crate::error::RunnerError> {
        config.validate()?;
        let token = BearerToken::parse(bearer_token)?;
        let endpoint = K8sEndpoint::http(host, port)?;
        Ok(Self {
            endpoint,
            token,
            config,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            submit_lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            pool: ConnectionPool::new(),
            log_cache: crate::log_cache::TerminalLogCache::new(),
        })
    }

    #[cfg(feature = "testing")]
    pub fn with_request_timeout(
        mut self,
        timeout: std::time::Duration,
    ) -> Result<Self, crate::error::RunnerError> {
        if timeout.is_zero() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "request_timeout",
                reason: "must be greater than zero".to_owned(),
            });
        }
        self.request_timeout = timeout;
        assert!(!self.request_timeout.is_zero());
        Ok(self)
    }

    #[must_use]
    pub fn config(&self) -> &crate::k8s_manifest::K8sRunnerConfig {
        &self.config
    }

    fn build_request(
        &self,
        authority: &str,
        method: &http::Method,
        path_and_query: &str,
        accept: &str,
        body: Option<&bytes::Bytes>,
    ) -> Result<http::Request<http_body_util::Full<bytes::Bytes>>, crate::error::RunnerError> {
        let mut builder = http::Request::builder()
            .method(method.clone())
            .uri(path_and_query)
            .header(http::header::HOST, authority)
            .header(http::header::ACCEPT, accept)
            .header(http::header::AUTHORIZATION, self.token.as_header_value());
        let body_bytes = match body {
            Some(raw) => {
                builder = builder.header(http::header::CONTENT_TYPE, "application/json");
                raw.clone()
            },
            None => bytes::Bytes::new(),
        };
        builder.body(http_body_util::Full::new(body_bytes)).map_err(|error| {
            crate::error::RunnerError::InvalidConfig {
                field: "kubernetes http request",
                reason: error.to_string(),
            }
        })
    }

    async fn send_request(
        &self,
        method: http::Method,
        path_and_query: &str,
        accept: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(http::StatusCode, bytes::Bytes), crate::error::RunnerError> {
        #[cfg(feature = "testing")]
        let request_timeout = self.request_timeout;
        #[cfg(not(feature = "testing"))]
        let request_timeout = DEFAULT_REQUEST_TIMEOUT;
        assert!(path_and_query.starts_with('/'));
        assert!(!request_timeout.is_zero());

        let authority = self.endpoint.authority();
        let body_bytes = body.map(bytes::Bytes::from);

        tokio::time::timeout(
            request_timeout,
            self.execute_http1(authority, &method, path_and_query, accept, body_bytes.as_ref()),
        )
        .await
        .map_err(|_elapsed| crate::error::RunnerError::Http {
            context: "kubernetes api request",
            message: format!("timed out after {request_timeout:?}"),
        })?
    }

    async fn execute_http1(
        &self,
        authority: &str,
        method: &http::Method,
        path_and_query: &str,
        accept: &str,
        body: Option<&bytes::Bytes>,
    ) -> Result<(http::StatusCode, bytes::Bytes), crate::error::RunnerError> {
        if let Some(pooled) = self.pool.checkout().await {
            let request = self.build_request(authority, method, path_and_query, accept, body)?;
            match send_on_connection(pooled, request).await {
                Ok((status, response_body, reusable)) => {
                    if let Some(conn) = reusable {
                        self.pool.checkin(conn, tokio::time::Instant::now()).await;
                    }
                    return Ok((status, response_body));
                },
                Err(SendFailure::StaleConnection(_)) if *method == http::Method::GET => {
                    tracing::debug!(
                        path = path_and_query,
                        "retrying idempotent GET on fresh kubernetes api connection",
                    );
                },
                Err(failure) => return Err(failure.into_error()),
            }
        }

        let fresh = self.connect_and_handshake(authority).await?;
        let request = self.build_request(authority, method, path_and_query, accept, body)?;
        let (status, response_body, reusable) =
            send_on_connection(fresh, request).await.map_err(SendFailure::into_error)?;
        if let Some(conn) = reusable {
            self.pool.checkin(conn, tokio::time::Instant::now()).await;
        }
        Ok((status, response_body))
    }

    async fn send_log_request(
        &self,
        path_and_query: &str,
        offset: u64,
        max_bytes: usize,
        pod_terminal: bool,
    ) -> Result<LogResponse, crate::error::RunnerError> {
        #[cfg(feature = "testing")]
        let request_timeout = self.request_timeout;
        #[cfg(not(feature = "testing"))]
        let request_timeout = DEFAULT_REQUEST_TIMEOUT;
        assert!(path_and_query.starts_with('/'));
        assert!(!request_timeout.is_zero());

        let authority = self.endpoint.authority();
        tokio::time::timeout(
            request_timeout,
            self.execute_log_http1(authority, path_and_query, offset, max_bytes, pod_terminal),
        )
        .await
        .map_err(|_elapsed| crate::error::RunnerError::Http {
            context: "kubernetes api request",
            message: format!("timed out after {request_timeout:?}"),
        })?
    }

    async fn execute_log_http1(
        &self,
        authority: &str,
        path_and_query: &str,
        offset: u64,
        max_bytes: usize,
        pod_terminal: bool,
    ) -> Result<LogResponse, crate::error::RunnerError> {
        if let Some(pooled) = self.pool.checkout().await {
            let request =
                self.build_request(authority, &http::Method::GET, path_and_query, "*/*", None)?;
            match stream_log_on_connection(pooled, request, offset, max_bytes, pod_terminal).await {
                Ok((response, reusable)) => {
                    if let Some(conn) = reusable {
                        self.pool.checkin(conn, tokio::time::Instant::now()).await;
                    }
                    return Ok(response);
                },
                Err(SendFailure::StaleConnection(_)) => {
                    tracing::debug!(
                        path = path_and_query,
                        "retrying idempotent GET on fresh kubernetes api connection",
                    );
                },
                Err(failure) => return Err(failure.into_error()),
            }
        }

        let fresh = self.connect_and_handshake(authority).await?;
        let request =
            self.build_request(authority, &http::Method::GET, path_and_query, "*/*", None)?;
        let (response, reusable) =
            stream_log_on_connection(fresh, request, offset, max_bytes, pod_terminal)
                .await
                .map_err(SendFailure::into_error)?;
        if let Some(conn) = reusable {
            self.pool.checkin(conn, tokio::time::Instant::now()).await;
        }
        Ok(response)
    }

    async fn connect_and_handshake(
        &self,
        authority: &str,
    ) -> Result<PooledConnection, crate::error::RunnerError> {
        let tcp = tokio::net::TcpStream::connect(authority).await.map_err(|source| {
            crate::error::RunnerError::Io { context: "connect to kubernetes api server", source }
        })?;

        match &self.endpoint.transport {
            K8sTransport::Https { server_name, tls } => {
                let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::clone(tls));
                let tls_stream =
                    connector.connect(server_name.clone(), tcp).await.map_err(|source| {
                        crate::error::RunnerError::Io {
                            context: "tls handshake with kubernetes api server",
                            source,
                        }
                    })?;
                handshake_stream(tls_stream).await
            },
            #[cfg(feature = "testing")]
            K8sTransport::Http => handshake_stream(tcp).await,
        }
    }

    async fn list_jobs(&self) -> Result<Vec<K8sJob>, crate::error::RunnerError> {
        let path = format!(
            concat!(
                "/apis/batch/v1/namespaces/{}/jobs",
                "?labelSelector=app%3D{}%2Capp.kubernetes.io%2Fmanaged-by%3D{}",
            ),
            self.config.namespace,
            crate::k8s_manifest::APP_JOB_VALUE,
            crate::k8s_manifest::MANAGED_BY_VALUE,
        );
        let (status, body) =
            self.send_request(http::Method::GET, &path, "application/json", None).await?;
        if !status.is_success() {
            return Err(parse_api_error(status, &body));
        }
        let list: K8sJobList =
            serde_json::from_slice(&body).map_err(|error| crate::error::RunnerError::Parse {
                context: "kubernetes job list",
                message: error.to_string(),
            })?;
        Ok(list.items)
    }

    async fn list_job_pods(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<Vec<K8sPod>, crate::error::RunnerError> {
        let path = format!(
            "/api/v1/namespaces/{}/pods?labelSelector=job-name%3D{}",
            self.config.namespace,
            handle.as_str(),
        );
        let (status, body) =
            self.send_request(http::Method::GET, &path, "application/json", None).await?;
        if !status.is_success() {
            return Err(parse_api_error(status, &body));
        }
        let list: K8sPodList =
            serde_json::from_slice(&body).map_err(|error| crate::error::RunnerError::Parse {
                context: "kubernetes pod list",
                message: error.to_string(),
            })?;
        Ok(list.items)
    }
}

#[async_trait::async_trait]
impl crate::spec::Runner for K8sClient {
    async fn submit(
        &self,
        spec: &crate::spec::RunSpec,
    ) -> Result<crate::spec::JobHandle, crate::error::RunnerError> {
        let expected_handle = crate::spec::JobHandle::for_run(spec.run_id);
        let manifest = crate::k8s_manifest::build_job_manifest(spec, &self.config)?;
        let payload =
            serde_json::to_vec(&manifest).map_err(|error| crate::error::RunnerError::Parse {
                context: "serialize kubernetes job manifest",
                message: error.to_string(),
            })?;

        let submit_guard = self.submit_lock.lock().await;
        let jobs = self.list_jobs().await?;
        if has_job(&jobs, &expected_handle) {
            return Err(crate::error::RunnerError::AlreadyExists {
                handle: expected_handle.as_str().to_owned(),
            });
        }
        let active = active_job_count(&jobs);
        let max_jobs = self.config.budget.max_concurrent_jobs.get();
        if active >= max_jobs {
            return Err(crate::error::RunnerError::CapacityExceeded { active, max: max_jobs });
        }

        let path = format!("/apis/batch/v1/namespaces/{}/jobs", self.config.namespace);
        let (status, body) =
            self.send_request(http::Method::POST, &path, "application/json", Some(payload)).await?;
        if !status.is_success() {
            return Err(parse_submit_error(status, &body, &expected_handle));
        }
        let created: K8sJob =
            serde_json::from_slice(&body).map_err(|error| crate::error::RunnerError::Parse {
                context: "kubernetes created job response",
                message: error.to_string(),
            })?;
        let Some(name) = created.metadata.and_then(|meta| meta.name) else {
            return Err(crate::error::RunnerError::Parse {
                context: "kubernetes created job response",
                message: "created job is missing metadata.name".to_owned(),
            });
        };
        let handle = crate::spec::JobHandle::parse(&name).map_err(|error| {
            crate::error::RunnerError::Parse {
                context: "kubernetes created job response",
                message: error.to_string(),
            }
        })?;
        if handle != expected_handle {
            return Err(crate::error::RunnerError::Parse {
                context: "kubernetes created job response",
                message: format!(
                    "expected created job name '{}', got '{}'",
                    expected_handle.as_str(),
                    handle.as_str(),
                ),
            });
        }
        drop(submit_guard);
        Ok(handle)
    }

    fn can_repeat_submit(&self) -> bool {
        true
    }

    async fn poll(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<crate::spec::JobState, crate::error::RunnerError> {
        let path = format!(
            "/apis/batch/v1/namespaces/{}/jobs/{}",
            self.config.namespace,
            handle.as_str(),
        );
        let (status, body) =
            self.send_request(http::Method::GET, &path, "application/json", None).await?;
        if status == http::StatusCode::NOT_FOUND {
            return Err(crate::error::RunnerError::NotFound { handle: handle.as_str().to_owned() });
        }
        if !status.is_success() {
            return Err(parse_api_error(status, &body));
        }

        let job: K8sJob =
            serde_json::from_slice(&body).map_err(|error| crate::error::RunnerError::Parse {
                context: "kubernetes job status",
                message: error.to_string(),
            })?;

        if job.metadata.as_ref().and_then(|meta| meta.deletion_timestamp.as_ref()).is_some() {
            return Ok(crate::spec::JobState::Cancelled);
        }

        let job_status = job.status.unwrap_or_default();
        let mut is_complete = false;
        let mut failed_condition: Option<&K8sCondition> = None;
        let mut failure_target: Option<&K8sCondition> = None;
        for condition in job_status.conditions.iter().take(JOB_CONDITIONS_MAX) {
            if condition.status != "True" {
                continue;
            }
            match condition.condition_type.as_str() {
                "Complete" => is_complete = true,
                "Failed" => {
                    failed_condition.get_or_insert(condition);
                },
                "FailureTarget" => {
                    failure_target.get_or_insert(condition);
                },
                _ => {},
            }
        }

        if is_complete {
            return Ok(crate::spec::JobState::Succeeded);
        }
        let deadline_exceeded = failed_condition
            .into_iter()
            .chain(failure_target)
            .any(|condition| condition.reason.as_deref() == Some(DEADLINE_EXCEEDED_REASON));
        let still_active =
            job_status.active.unwrap_or(0) > 0 || job_status.terminating.unwrap_or(0) > 0;
        if deadline_exceeded {
            if failed_condition.is_some() || !still_active {
                return Ok(crate::spec::JobState::TimedOut);
            }
            let pods = self.list_job_pods(handle).await?;
            return Ok(pod_active_state(&pods));
        }
        if let Some(condition) = failed_condition {
            let pods = self.list_job_pods(handle).await?;
            let (exit_code, pod_reason) = extract_pod_failure(&pods);
            let reason = pod_reason
                .or_else(|| condition.reason.clone())
                .or_else(|| condition.message.clone())
                .unwrap_or_else(|| "JobFailed".to_owned());
            return Ok(crate::spec::JobState::Failed { exit_code, reason });
        }

        if job_status.succeeded.unwrap_or(0) > 0 {
            return Ok(crate::spec::JobState::Succeeded);
        }
        if still_active {
            let pods = self.list_job_pods(handle).await?;
            return Ok(pod_active_state(&pods));
        }

        Ok(crate::spec::JobState::Pending)
    }

    async fn cancel(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<(), crate::error::RunnerError> {
        self.log_cache.evict(handle);
        let path = format!(
            "/apis/batch/v1/namespaces/{}/jobs/{}?propagationPolicy=Background",
            self.config.namespace,
            handle.as_str(),
        );
        let (status, body) =
            self.send_request(http::Method::DELETE, &path, "application/json", None).await?;
        if status.is_success() || status == http::StatusCode::NOT_FOUND {
            return Ok(());
        }
        Err(parse_api_error(status, &body))
    }

    async fn read_logs(
        &self,
        handle: &crate::spec::JobHandle,
        offset: u64,
        max_bytes: usize,
    ) -> Result<crate::spec::LogChunk, crate::error::RunnerError> {
        if let Some(cached) = self.log_cache.get(handle) {
            return Ok(crate::spec::slice_log_buffer(&cached, offset, max_bytes, true));
        }
        let pods = self.list_job_pods(handle).await?;
        let Some(pod) = pods.first() else {
            return Ok(crate::spec::LogChunk {
                bytes: Vec::new(),
                next_offset: offset,
                complete: false,
            });
        };
        let Some(pod_name) = pod.metadata.as_ref().and_then(|meta| meta.name.as_deref()) else {
            return Err(crate::error::RunnerError::Parse {
                context: "kubernetes pod metadata",
                message: "pod entry is missing metadata.name".to_owned(),
            });
        };
        if let Err(reason) = crate::spec::validate_dns_subdomain(pod_name) {
            return Err(crate::error::RunnerError::Parse {
                context: "kubernetes pod metadata",
                message: format!("invalid pod name '{pod_name}': {reason}"),
            });
        }
        let phase = pod.status.as_ref().and_then(|pod_status| pod_status.phase.as_deref());
        let pod_terminal = matches!(phase, Some("Succeeded" | "Failed"));

        let path = format!(
            "/api/v1/namespaces/{}/pods/{pod_name}/log?container={}",
            self.config.namespace,
            crate::k8s_manifest::RUNNER_CONTAINER_NAME,
        );
        match self.send_log_request(&path, offset, max_bytes, pod_terminal).await? {
            LogResponse::Error { status, body } => {
                if status == http::StatusCode::BAD_REQUEST && !pod_terminal {
                    return Ok(crate::spec::LogChunk {
                        bytes: Vec::new(),
                        next_offset: offset,
                        complete: false,
                    });
                }
                if status == http::StatusCode::NOT_FOUND {
                    return Err(crate::error::RunnerError::NotFound {
                        handle: handle.as_str().to_owned(),
                    });
                }
                Err(parse_api_error(status, &body))
            },
            LogResponse::Streamed { chunk, cacheable } => {
                if let Some(payload) = cacheable {
                    self.log_cache.insert(handle.clone(), payload);
                }
                Ok(chunk)
            },
        }
    }
}

enum LogResponse {
    Error { status: http::StatusCode, body: bytes::Bytes },
    Streamed { chunk: crate::spec::LogChunk, cacheable: Option<bytes::Bytes> },
}

enum SendFailure {
    StaleConnection(crate::error::RunnerError),
    Fatal(crate::error::RunnerError),
}

impl SendFailure {
    fn into_error(self) -> crate::error::RunnerError {
        match self {
            Self::StaleConnection(error) | Self::Fatal(error) => error,
        }
    }
}

async fn handshake_stream<S>(stream: S) -> Result<PooledConnection, crate::error::RunnerError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let io = hyper_util::rt::TokioIo::new(stream);
    let (sender, connection) =
        hyper::client::conn::http1::handshake(io).await.map_err(|error| {
            crate::error::RunnerError::Http {
                context: "kubernetes http/1.1 handshake",
                message: error.to_string(),
            }
        })?;

    let driver = AbortOnDrop(tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!(%error, "kubernetes http connection ended");
        }
    }));

    Ok(PooledConnection { sender, _driver: driver, last_used: tokio::time::Instant::now() })
}

async fn send_on_connection(
    mut conn: PooledConnection,
    request: http::Request<http_body_util::Full<bytes::Bytes>>,
) -> Result<(http::StatusCode, bytes::Bytes, Option<PooledConnection>), SendFailure> {
    let response = conn.sender.send_request(request).await.map_err(|error| {
        if error.is_parse() {
            return SendFailure::Fatal(crate::error::RunnerError::Parse {
                context: "kubernetes api response",
                message: error.to_string(),
            });
        }
        let runner_error = crate::error::RunnerError::Http {
            context: "send kubernetes api request",
            message: error.to_string(),
        };
        if is_stale_connection_error(&error) {
            SendFailure::StaleConnection(runner_error)
        } else {
            SendFailure::Fatal(runner_error)
        }
    })?;
    let status = response.status();
    let keep_alive =
        response.version() == http::Version::HTTP_11 && !has_connection_close(response.headers());
    let limited = http_body_util::Limited::new(response.into_body(), RESPONSE_BODY_MAX_BYTES);
    let collected = limited.collect().await.map_err(|error| {
        let message = error.to_string();
        SendFailure::Fatal(if error.is::<http_body_util::LengthLimitError>() {
            crate::error::RunnerError::Parse { context: "kubernetes api response body", message }
        } else {
            crate::error::RunnerError::Http {
                context: "read kubernetes api response body",
                message,
            }
        })
    })?;
    let body = collected.to_bytes();
    assert!(body.len() <= RESPONSE_BODY_MAX_BYTES);

    let reusable = if keep_alive && conn.sender.ready().await.is_ok() && conn.sender.is_ready() {
        Some(conn)
    } else {
        None
    };
    Ok((status, body, reusable))
}

async fn stream_log_on_connection(
    mut conn: PooledConnection,
    request: http::Request<http_body_util::Full<bytes::Bytes>>,
    offset: u64,
    max_bytes: usize,
    pod_terminal: bool,
) -> Result<(LogResponse, Option<PooledConnection>), SendFailure> {
    let response = conn.sender.send_request(request).await.map_err(|error| {
        if error.is_parse() {
            return SendFailure::Fatal(crate::error::RunnerError::Parse {
                context: "kubernetes api response",
                message: error.to_string(),
            });
        }
        let runner_error = crate::error::RunnerError::Http {
            context: "send kubernetes api request",
            message: error.to_string(),
        };
        if is_stale_connection_error(&error) {
            SendFailure::StaleConnection(runner_error)
        } else {
            SendFailure::Fatal(runner_error)
        }
    })?;
    let status = response.status();
    let keep_alive =
        response.version() == http::Version::HTTP_11 && !has_connection_close(response.headers());
    if !status.is_success() {
        let limited = http_body_util::Limited::new(response.into_body(), RESPONSE_BODY_MAX_BYTES);
        let collected = limited.collect().await.map_err(|error| {
            let message = error.to_string();
            SendFailure::Fatal(if error.is::<http_body_util::LengthLimitError>() {
                crate::error::RunnerError::Parse {
                    context: "kubernetes api response body",
                    message,
                }
            } else {
                crate::error::RunnerError::Http {
                    context: "read kubernetes api response body",
                    message,
                }
            })
        })?;
        let body = collected.to_bytes();
        assert!(body.len() <= RESPONSE_BODY_MAX_BYTES);
        let reusable = if keep_alive && conn.sender.ready().await.is_ok() && conn.sender.is_ready()
        {
            Some(conn)
        } else {
            None
        };
        return Ok((LogResponse::Error { status, body }, reusable));
    }

    let capped = max_bytes.min(crate::spec::LOG_READ_MAX_BYTES);
    let capped_u64 = u64::try_from(capped).unwrap_or(u64::MAX);
    let slice_end = offset.saturating_add(capped_u64);
    let mut stream_pos = 0_u64;
    let mut slice_bytes = Vec::new();
    let mut has_more_after_slice = false;
    let mut cache_buf = pod_terminal.then(Vec::new);
    let mut incoming = response.into_body();

    while let Some(frame_result) = incoming.frame().await {
        let frame = frame_result.map_err(|error| {
            SendFailure::Fatal(crate::error::RunnerError::Http {
                context: "read kubernetes api response body",
                message: error.to_string(),
            })
        })?;
        let Some(data) = frame.data_ref() else {
            continue;
        };
        if data.is_empty() {
            continue;
        }

        if let Some(buf) = cache_buf.as_mut() {
            if buf.len().saturating_add(data.len()) <= RESPONSE_BODY_MAX_BYTES {
                buf.extend_from_slice(data);
            } else {
                cache_buf = None;
            }
        }

        let frame_start = stream_pos;
        let frame_len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        let frame_end = frame_start.saturating_add(frame_len);
        if capped > 0 && frame_end > offset && frame_start < slice_end {
            let copy_start = usize::try_from(offset.saturating_sub(frame_start)).unwrap_or(0);
            let copy_end = usize::try_from(slice_end.min(frame_end).saturating_sub(frame_start))
                .unwrap_or(data.len());
            slice_bytes.extend_from_slice(&data[copy_start..copy_end]);
        }
        if frame_end > slice_end {
            has_more_after_slice = true;
        }
        stream_pos = frame_end;
    }

    let bytes_len = u64::try_from(slice_bytes.len()).unwrap_or(u64::MAX);
    let next_offset = offset.saturating_add(bytes_len);
    assert!(slice_bytes.len() <= capped);
    assert!(slice_bytes.len() <= crate::spec::LOG_READ_MAX_BYTES);
    assert!(next_offset >= offset);
    let complete = pod_terminal && !has_more_after_slice;
    let cacheable = cache_buf.map(bytes::Bytes::from);
    if let Some(payload) = cacheable.as_ref() {
        assert!(payload.len() <= RESPONSE_BODY_MAX_BYTES);
    }

    let reusable = if keep_alive && conn.sender.ready().await.is_ok() && conn.sender.is_ready() {
        Some(conn)
    } else {
        None
    };
    Ok((
        LogResponse::Streamed {
            chunk: crate::spec::LogChunk { bytes: slice_bytes, next_offset, complete },
            cacheable,
        },
        reusable,
    ))
}

fn has_connection_close(headers: &http::HeaderMap) -> bool {
    headers.get_all(http::header::CONNECTION).iter().any(|value| {
        value
            .to_str()
            .is_ok_and(|raw| raw.split(',').any(|token| token.trim().eq_ignore_ascii_case("close")))
    })
}

fn is_stale_connection_error(error: &hyper::Error) -> bool {
    if error.is_closed()
        || error.is_incomplete_message()
        || error.is_canceled()
        || error.is_shutdown()
    {
        return true;
    }
    let mut source = std::error::Error::source(error);
    while let Some(err) = source {
        if let Some(io_err) = err.downcast_ref::<std::io::Error>() {
            return matches!(
                io_err.kind(),
                std::io::ErrorKind::UnexpectedEof
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::BrokenPipe
                    | std::io::ErrorKind::ConnectionAborted
            );
        }
        source = err.source();
    }
    false
}

fn read_bounded_file(
    path: &std::path::Path,
    max_bytes: usize,
    context: &'static str,
) -> Result<Vec<u8>, crate::error::RunnerError> {
    assert!(max_bytes > 0);
    let file = std::fs::File::open(path)
        .map_err(|source| crate::error::RunnerError::Io { context, source })?;
    let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    let read_bytes = file
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|source| crate::error::RunnerError::Io { context, source })?;
    assert_eq!(read_bytes, bytes.len());
    if bytes.len() > max_bytes {
        return Err(crate::error::RunnerError::InvalidConfig {
            field: context,
            reason: format!("file exceeds maximum size of {max_bytes} bytes"),
        });
    }
    Ok(bytes)
}

fn build_tls_config(ca_cert_pem: &[u8]) -> Result<rustls::ClientConfig, crate::error::RunnerError> {
    if ca_cert_pem.len() > CA_CERT_PEM_BYTES_MAX {
        return Err(crate::error::RunnerError::Tls {
            message: format!("ca.crt exceeds maximum size of {CA_CERT_PEM_BYTES_MAX} bytes"),
        });
    }
    let mut root_store = rustls::RootCertStore::empty();
    let mut added = 0usize;
    for parsed in rustls_pki_types::CertificateDer::pem_slice_iter(ca_cert_pem) {
        if added >= CA_CERTS_MAX {
            return Err(crate::error::RunnerError::Tls {
                message: format!("ca.crt exceeds maximum of {CA_CERTS_MAX} certificates"),
            });
        }
        let cert = parsed.map_err(|error| crate::error::RunnerError::Tls {
            message: format!("invalid PEM certificate in ca.crt: {error}"),
        })?;
        root_store.add(cert).map_err(|error| crate::error::RunnerError::Tls {
            message: format!("failed to add CA certificate to root store: {error}"),
        })?;
        added = added.saturating_add(1);
    }
    if added == 0 {
        return Err(crate::error::RunnerError::Tls {
            message: "ca.crt contained no PEM certificates".to_owned(),
        });
    }
    assert!(added <= CA_CERTS_MAX);
    #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let tls_config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| crate::error::RunnerError::Tls { message: error.to_string() })?
        .with_root_certificates(root_store)
        .with_no_client_auth();
    Ok(tls_config)
}

fn validate_host(host: &str) -> Result<(), crate::error::RunnerError> {
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Ok(());
    }
    let lowered = host.to_ascii_lowercase();
    if let Err(reason) = crate::spec::validate_dns_subdomain(&lowered) {
        return Err(crate::error::RunnerError::InvalidConfig {
            field: "host",
            reason: format!("invalid hostname or IP address '{host}': {reason}"),
        });
    }
    Ok(())
}

fn format_authority(host: &str, port: std::num::NonZeroU16) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

fn read_k8s_env(name: &'static str) -> Result<String, crate::error::RunnerError> {
    #[expect(
        clippy::disallowed_methods,
        reason = "Kubernetes injects API service endpoint exclusively via pod environment"
    )]
    let raw = std::env::var(name).map_err(|error| crate::error::RunnerError::InvalidConfig {
        field: name,
        reason: error.to_string(),
    })?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(crate::error::RunnerError::InvalidConfig {
            field: name,
            reason: "environment variable is empty".to_owned(),
        });
    }
    Ok(trimmed.to_owned())
}

fn truncate_utf8(raw: &str, max_bytes: usize) -> String {
    let end = raw.floor_char_boundary(max_bytes);
    raw[..end].to_owned()
}

fn parse_api_error_parts(status: http::StatusCode, body: &[u8]) -> (u16, String, String) {
    let (reason, message) = if let Ok(parsed) = serde_json::from_slice::<K8sStatusResponse>(body) {
        (
            truncate_utf8(
                &parsed.reason.unwrap_or_else(|| status.to_string()),
                API_ERROR_BODY_BYTES_MAX,
            ),
            truncate_utf8(&parsed.message.unwrap_or_default(), API_ERROR_BODY_BYTES_MAX),
        )
    } else {
        let truncated = &body[..body.len().min(API_ERROR_BODY_BYTES_MAX)];
        (
            status.canonical_reason().unwrap_or("Unknown").to_owned(),
            truncate_utf8(&String::from_utf8_lossy(truncated), API_ERROR_BODY_BYTES_MAX),
        )
    };
    assert!(reason.len() <= API_ERROR_BODY_BYTES_MAX);
    assert!(message.len() <= API_ERROR_BODY_BYTES_MAX);
    (status.as_u16(), reason, message)
}

fn parse_api_error(status: http::StatusCode, body: &[u8]) -> crate::error::RunnerError {
    let (status, reason, message) = parse_api_error_parts(status, body);
    crate::error::RunnerError::KubernetesApi { status, reason, message }
}

fn parse_submit_error(
    status: http::StatusCode,
    body: &[u8],
    handle: &crate::spec::JobHandle,
) -> crate::error::RunnerError {
    assert!(!status.is_success());
    let (code, reason, message) = parse_api_error_parts(status, body);
    if status == http::StatusCode::CONFLICT && reason == ALREADY_EXISTS_REASON {
        return crate::error::RunnerError::AlreadyExists { handle: handle.as_str().to_owned() };
    }
    if matches!(
        status,
        http::StatusCode::BAD_REQUEST
            | http::StatusCode::FORBIDDEN
            | http::StatusCode::UNPROCESSABLE_ENTITY
    ) {
        return crate::error::RunnerError::JobRefused { status: code, reason, message };
    }
    crate::error::RunnerError::KubernetesApi { status: code, reason, message }
}

fn has_job(jobs: &[K8sJob], handle: &crate::spec::JobHandle) -> bool {
    jobs.iter()
        .filter_map(|job| job.metadata.as_ref())
        .any(|meta| meta.name.as_deref() == Some(handle.as_str()))
}

fn active_job_count(jobs: &[K8sJob]) -> u32 {
    let mut active = 0_u32;
    for job in jobs.iter().take(ACTIVE_JOBS_LIST_MAX) {
        if job.metadata.as_ref().and_then(|meta| meta.deletion_timestamp.as_ref()).is_some() {
            continue;
        }
        let Some(job_status) = &job.status else {
            active = active.saturating_add(1);
            continue;
        };
        let is_terminal = job_status.conditions.iter().take(JOB_CONDITIONS_MAX).any(|cond| {
            cond.status == "True" && matches!(cond.condition_type.as_str(), "Complete" | "Failed")
        }) || (job_status.active.unwrap_or(0) == 0
            && job_status.terminating.unwrap_or(0) == 0
            && (job_status.succeeded.unwrap_or(0) > 0 || job_status.failed.unwrap_or(0) > 0));
        if !is_terminal {
            active = active.saturating_add(1);
        }
    }
    active
}

fn pod_active_state(pods: &[K8sPod]) -> crate::spec::JobState {
    let running = pods.iter().take(JOB_PODS_MAX).any(|pod| {
        pod.status.as_ref().and_then(|pod_status| pod_status.phase.as_deref()) == Some("Running")
    });
    if running {
        return crate::spec::JobState::Running;
    }
    pods.iter()
        .take(JOB_PODS_MAX)
        .filter_map(|pod| pod.status.as_ref())
        .find_map(pod_start_block)
        .map_or(crate::spec::JobState::Pending, crate::spec::JobState::Blocked)
}

fn pod_start_block(status: &K8sPodStatus) -> Option<crate::spec::StartBlock> {
    if status.phase.as_deref() != Some("Pending") {
        return None;
    }
    let waiting = status
        .container_statuses
        .iter()
        .take(POD_CONTAINERS_MAX)
        .filter_map(|container| container.state.as_ref()?.waiting.as_ref())
        .map(|waiting| (waiting.reason.as_deref(), waiting.message.as_deref()));
    let unscheduled = status
        .conditions
        .iter()
        .take(POD_CONDITIONS_MAX)
        .filter(|condition| {
            condition.condition_type == "PodScheduled" && condition.status == "False"
        })
        .map(|condition| (condition.reason.as_deref(), condition.message.as_deref()));
    waiting.chain(unscheduled).find_map(|(reason, message)| {
        let reason = reason.filter(|text| !text.is_empty())?;
        (!NORMAL_WAITING_REASONS.contains(&reason))
            .then(|| crate::spec::StartBlock::new(reason, message))
    })
}

fn extract_pod_failure(pods: &[K8sPod]) -> (Option<i32>, Option<String>) {
    let mut fallback_terminated: Option<(Option<i32>, Option<String>)> = None;
    let mut fallback_pod_reason: Option<String> = None;

    for pod in pods.iter().take(JOB_PODS_MAX) {
        let Some(status) = &pod.status else {
            continue;
        };
        for container in status.container_statuses.iter().take(POD_CONTAINERS_MAX) {
            if let Some(terminated) =
                container.state.as_ref().and_then(|state| state.terminated.as_ref()).or_else(|| {
                    container.last_state.as_ref().and_then(|state| state.terminated.as_ref())
                })
            {
                let reason = terminated
                    .reason
                    .as_deref()
                    .filter(|text| !text.is_empty())
                    .or_else(|| terminated.message.as_deref().filter(|text| !text.is_empty()))
                    .map(str::to_owned);
                if container.name.as_deref() == Some(crate::k8s_manifest::RUNNER_CONTAINER_NAME) {
                    return (terminated.exit_code, reason);
                }
                if fallback_terminated.is_none() {
                    fallback_terminated = Some((terminated.exit_code, reason));
                }
            }
        }
        if fallback_pod_reason.is_none()
            && let Some(reason) = status.reason.as_deref().filter(|text| !text.is_empty())
        {
            fallback_pod_reason = Some(reason.to_owned());
        }
    }

    if let Some(found) = fallback_terminated {
        return found;
    }
    (None, fallback_pod_reason)
}

#[derive(serde::Deserialize)]
struct K8sStatusResponse {
    reason: Option<String>,
    message: Option<String>,
}

#[derive(serde::Deserialize)]
struct K8sMetadata {
    name: Option<String>,
    #[serde(rename = "deletionTimestamp")]
    deletion_timestamp: Option<String>,
}

#[derive(serde::Deserialize)]
struct K8sJobList {
    #[serde(default)]
    items: Vec<K8sJob>,
}

#[derive(serde::Deserialize)]
struct K8sJob {
    metadata: Option<K8sMetadata>,
    status: Option<K8sJobStatus>,
}

#[derive(Default, serde::Deserialize)]
struct K8sJobStatus {
    active: Option<u32>,
    terminating: Option<u32>,
    succeeded: Option<u32>,
    failed: Option<u32>,
    #[serde(default)]
    conditions: Vec<K8sCondition>,
}

#[derive(serde::Deserialize)]
struct K8sCondition {
    #[serde(rename = "type")]
    condition_type: String,
    status: String,
    reason: Option<String>,
    message: Option<String>,
}

#[derive(serde::Deserialize)]
struct K8sPodList {
    #[serde(default)]
    items: Vec<K8sPod>,
}

#[derive(serde::Deserialize)]
struct K8sPod {
    metadata: Option<K8sMetadata>,
    status: Option<K8sPodStatus>,
}

#[derive(serde::Deserialize)]
struct K8sPodStatus {
    phase: Option<String>,
    reason: Option<String>,
    #[serde(default)]
    conditions: Vec<K8sCondition>,
    #[serde(default, rename = "containerStatuses")]
    container_statuses: Vec<K8sContainerStatus>,
}

#[derive(serde::Deserialize)]
struct K8sContainerStatus {
    name: Option<String>,
    state: Option<K8sContainerState>,
    #[serde(rename = "lastState")]
    last_state: Option<K8sContainerState>,
}

#[derive(serde::Deserialize)]
struct K8sContainerState {
    waiting: Option<K8sContainerWaiting>,
    terminated: Option<K8sContainerTerminated>,
}

#[derive(serde::Deserialize)]
struct K8sContainerWaiting {
    reason: Option<String>,
    message: Option<String>,
}

#[derive(serde::Deserialize)]
struct K8sContainerTerminated {
    #[serde(rename = "exitCode")]
    exit_code: Option<i32>,
    reason: Option<String>,
    message: Option<String>,
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn bearer_token_debug_is_redacted_and_rejects_invalid_values() {
        let token =
            crate::k8s_client::BearerToken::parse("super-secret-sa-jwt".to_owned()).unwrap();
        let formatted = format!("{token:?}");
        assert!(!formatted.contains("super-secret-sa-jwt"));
        assert!(formatted.contains("REDACTED"));

        let max_token = "a".repeat(64 * 1024);
        assert!(crate::k8s_client::BearerToken::parse(max_token).is_ok());
        assert!(crate::k8s_client::BearerToken::parse("a".repeat(64 * 1024 + 1)).is_err());

        for bad in ["", "bad token", "line1\r\nX-Evil: 1", "has\0nul"] {
            assert!(crate::k8s_client::BearerToken::parse(bad.to_owned()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn endpoint_formats_ipv6_and_ipv4_authorities_and_rejects_bad_hosts() {
        let ipv4 = crate::k8s_client::K8sEndpoint::http("10.96.0.1", 443).unwrap();
        assert_eq!(ipv4.authority(), "10.96.0.1:443");
        let ipv4_debug = format!("{ipv4:?}");
        assert!(ipv4_debug.contains("10.96.0.1:443"));
        assert!(ipv4_debug.contains("tls: false"));

        let tls = std::sync::Arc::new(
            crate::k8s_client::build_tls_config(TEST_CA_PEM.as_bytes()).unwrap(),
        );
        let https = crate::k8s_client::K8sEndpoint::https("10.96.0.1", 443, tls).unwrap();
        assert_eq!(https.authority(), "10.96.0.1:443");
        let https_debug = format!("{https:?}");
        assert!(https_debug.contains("10.96.0.1:443"));
        assert!(https_debug.contains("tls: true"));

        let ipv6 = crate::k8s_client::K8sEndpoint::http("fd00::1", 6443).unwrap();
        assert_eq!(ipv6.authority(), "[fd00::1]:6443");

        let dns = crate::k8s_client::K8sEndpoint::http("kubernetes.default.svc", 443).unwrap();
        assert_eq!(dns.authority(), "kubernetes.default.svc:443");

        for bad in ["", "[::1]", "bad/host", "evil@host", "host:443", "host\r\n"] {
            assert!(crate::k8s_client::K8sEndpoint::http(bad, 443).is_err(), "{bad:?}");
        }
        assert!(crate::k8s_client::K8sEndpoint::http("127.0.0.1", 0).is_err());
    }

    #[test]
    fn build_tls_config_enforces_pem_presence_and_size_limit() {
        let err = crate::k8s_client::build_tls_config(b"").unwrap_err();
        assert!(matches!(err, crate::error::RunnerError::Tls { .. }));

        let max_bytes = 1024 * 1024;
        let pad_len = max_bytes - TEST_CA_PEM.len();
        let mut exact_pem = vec![b'\n'; pad_len];
        exact_pem.extend_from_slice(TEST_CA_PEM.as_bytes());
        assert_eq!(exact_pem.len(), max_bytes);
        assert!(crate::k8s_client::build_tls_config(&exact_pem).is_ok());

        exact_pem.push(b'\n');
        let oversized = crate::k8s_client::build_tls_config(&exact_pem).unwrap_err();
        assert!(matches!(oversized, crate::error::RunnerError::Tls { .. }));
    }

    #[tokio::test]
    async fn abort_on_drop_cancels_pending_task() {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let handle = tokio::spawn(async move {
            std::future::pending::<()>().await;
            drop(tx);
        });
        let guard = crate::k8s_client::AbortOnDrop(handle);
        drop(guard);
        assert!(rx.await.is_err());
    }

    #[test]
    fn read_bounded_file_enforces_exact_byte_limit() {
        let path = std::env::temp_dir()
            .join(format!("garimpo-bounded-file-{}", uuid::Uuid::new_v4().simple()));
        std::fs::write(&path, b"12345678").unwrap();

        let exact = crate::k8s_client::read_bounded_file(&path, 8, "test").unwrap();
        assert_eq!(exact, b"12345678");

        let over_by_one = crate::k8s_client::read_bounded_file(&path, 7, "test").unwrap_err();
        assert!(matches!(over_by_one, crate::error::RunnerError::InvalidConfig { .. }));

        let removed = std::fs::remove_file(&path);
        drop(removed);
    }

    #[test]
    fn read_k8s_env_rejects_unset_variable() {
        let err =
            crate::k8s_client::read_k8s_env("GARIMPO_TEST_UNSET_K8S_ENDPOINT_VAR").unwrap_err();
        assert!(matches!(
            err,
            crate::error::RunnerError::InvalidConfig {
                field: "GARIMPO_TEST_UNSET_K8S_ENDPOINT_VAR",
                ..
            }
        ));
    }

    #[test]
    fn extract_pod_failure_prefers_runner_container_over_sidecars() {
        let pods = vec![crate::k8s_client::K8sPod {
            metadata: None,
            status: Some(crate::k8s_client::K8sPodStatus {
                phase: Some("Failed".to_owned()),
                reason: None,
                conditions: Vec::new(),
                container_statuses: vec![
                    crate::k8s_client::K8sContainerStatus {
                        name: Some("sidecar".to_owned()),
                        state: Some(crate::k8s_client::K8sContainerState {
                            waiting: None,
                            terminated: Some(crate::k8s_client::K8sContainerTerminated {
                                exit_code: Some(0),
                                reason: Some("Completed".to_owned()),
                                message: None,
                            }),
                        }),
                        last_state: None,
                    },
                    crate::k8s_client::K8sContainerStatus {
                        name: Some("runner".to_owned()),
                        state: Some(crate::k8s_client::K8sContainerState {
                            waiting: None,
                            terminated: Some(crate::k8s_client::K8sContainerTerminated {
                                exit_code: Some(137),
                                reason: Some("OOMKilled".to_owned()),
                                message: None,
                            }),
                        }),
                        last_state: None,
                    },
                ],
            }),
        }];
        assert_eq!(
            crate::k8s_client::extract_pod_failure(&pods),
            (Some(137), Some("OOMKilled".to_owned())),
        );

        let last_state_pods = vec![crate::k8s_client::K8sPod {
            metadata: None,
            status: Some(crate::k8s_client::K8sPodStatus {
                phase: Some("Failed".to_owned()),
                reason: None,
                conditions: Vec::new(),
                container_statuses: vec![crate::k8s_client::K8sContainerStatus {
                    name: Some("runner".to_owned()),
                    state: None,
                    last_state: Some(crate::k8s_client::K8sContainerState {
                        waiting: None,
                        terminated: Some(crate::k8s_client::K8sContainerTerminated {
                            exit_code: Some(137),
                            reason: Some("OOMKilled".to_owned()),
                            message: None,
                        }),
                    }),
                }],
            }),
        }];
        assert_eq!(
            crate::k8s_client::extract_pod_failure(&last_state_pods),
            (Some(137), Some("OOMKilled".to_owned())),
        );

        let empty_reason_pods = vec![crate::k8s_client::K8sPod {
            metadata: None,
            status: Some(crate::k8s_client::K8sPodStatus {
                phase: Some("Failed".to_owned()),
                reason: Some(String::new()),
                conditions: Vec::new(),
                container_statuses: vec![crate::k8s_client::K8sContainerStatus {
                    name: Some("runner".to_owned()),
                    state: None,
                    last_state: Some(crate::k8s_client::K8sContainerState {
                        waiting: None,
                        terminated: Some(crate::k8s_client::K8sContainerTerminated {
                            exit_code: Some(137),
                            reason: Some(String::new()),
                            message: Some("OOMKilled".to_owned()),
                        }),
                    }),
                }],
            }),
        }];
        assert_eq!(
            crate::k8s_client::extract_pod_failure(&empty_reason_pods),
            (Some(137), Some("OOMKilled".to_owned())),
        );
    }

    #[test]
    fn has_connection_close_detects_case_insensitive_and_comma_separated_tokens() {
        let mut headers = http::HeaderMap::new();
        assert!(!crate::k8s_client::has_connection_close(&headers));

        headers.insert(http::header::CONNECTION, http::HeaderValue::from_static("keep-alive"));
        assert!(!crate::k8s_client::has_connection_close(&headers));

        headers
            .insert(http::header::CONNECTION, http::HeaderValue::from_static("keep-alive, Close"));
        assert!(crate::k8s_client::has_connection_close(&headers));
    }

    #[tokio::test]
    async fn connection_pool_enforces_idle_cap_and_60_second_ttl() {
        let pool = crate::k8s_client::ConnectionPool::new();
        let now = tokio::time::Instant::now();
        let mut server_ends = Vec::new();

        for _ in 0..5 {
            let (client_end, server_end) = tokio::io::duplex(64);
            server_ends.push(server_end);
            let mut conn = crate::k8s_client::handshake_stream(client_end).await.unwrap();
            conn.sender.ready().await.unwrap();
            pool.checkin(conn, now).await;
        }

        assert_eq!(pool.0.lock().await.len(), crate::k8s_client::POOL_IDLE_MAX);

        let before_ttl = now + std::time::Duration::from_secs(59);
        let checked_out = pool.checkout_at(before_ttl).await;
        assert!(checked_out.is_some());
        assert_eq!(pool.0.lock().await.len(), crate::k8s_client::POOL_IDLE_MAX - 1);

        let at_ttl = now + crate::k8s_client::POOL_IDLE_TTL;
        assert!(pool.checkout_at(at_ttl).await.is_none());
        assert_eq!(pool.0.lock().await.len(), 0);
        drop(server_ends);
    }
}
