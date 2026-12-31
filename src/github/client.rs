use http_body_util::BodyExt as _;
use rustls_pki_types::pem::PemObject as _;

pub const DEFAULT_API_BASE_URL: &str = "https://api.github.com";
pub const GITHUB_API_VERSION: &str = "2022-11-28";
pub const GITHUB_ACCEPT: &str = "application/vnd.github+json";
pub const GITHUB_RAW_ACCEPT: &str = "application/vnd.github.raw+json";
pub const CHECK_RUN_ANNOTATIONS_PER_REQUEST_MAX: usize = 50;

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(2_500);
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1_500);
const OPERATION_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(8_000);
const TOKEN_CACHE_TTL: std::time::Duration = std::time::Duration::from_mins(50);
const JWT_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(480);
const IDLE_CONNECTIONS_MAX: usize = 8;
const IDLE_CONNECTION_TTL: std::time::Duration = std::time::Duration::from_secs(15);
const CONNECT_ADDRESSES_MAX: usize = 16;
const COMMIT_CHECK_RUNS_PER_PAGE: usize = 100;
const JOB_LOCKS_PRUNE_THRESHOLD: usize = 256;
const TOKEN_CACHE_ENTRIES_MAX: usize = 64;
const INSTALLATION_CACHE_ENTRIES_MAX: usize = 512;
const INSTALLATIONS_MAX: usize = 64;
const INSTALLATION_REPOS_PER_PAGE: usize = 100;
const INSTALLATION_REPOS_PAGES_MAX: usize = 10;
const ACCESSIBLE_REPOS_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(30);
const ACCESS_TOKEN_BYTES_MAX: usize = 4_096;
const REPO_FILE_PATH_MAX_LEN: usize = 256;
const REPO_FILE_REF_MAX_LEN: usize = 255;
const RESPONSE_BODY_MAX_BYTES: usize = 1024 * 1024;
const RESPONSE_FRAMES_MAX: usize = 4_096;
const URL_MAX_LEN: usize = 2_048;
const ERROR_BODY_SNIPPET_MAX_BYTES: usize = 512;
const CA_CERT_PEM_BYTES_MAX: usize = 4 * 1024 * 1024;
const CA_BUNDLE_CANDIDATES: &[&str] = &[
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/ssl/certs/ca-bundle.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/cert.pem",
];
const USER_AGENT: &str = "garimpo";
const HOOK_DELIVERY_BODY_MAX_BYTES: usize = 4 * 1024 * 1024;
const HOOK_CURSOR_MAX_LEN: usize = 512;
const PULL_REQUESTS_PAGE_BODY_MAX_BYTES: usize = 8 * 1024 * 1024;
const PULL_REQUESTS_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const PULL_REQUESTS_OPERATION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

const _: () = assert!(!CONNECT_TIMEOUT.is_zero());
const _: () = assert!(CONNECT_TIMEOUT.as_millis() <= REQUEST_TIMEOUT.as_millis());
const _: () = assert!(IDLE_CONNECTION_TTL.as_secs() > 0);
const _: () = assert!(IDLE_CONNECTION_TTL.as_secs() < 60);
const _: () = assert!(CONNECT_ADDRESSES_MAX > 0);
const _: () = assert!(COMMIT_CHECK_RUNS_PER_PAGE > 0);
const _: () = assert!(COMMIT_CHECK_RUNS_PER_PAGE <= 100);
const _: () = assert!(OPERATION_TIMEOUT.as_millis() >= REQUEST_TIMEOUT.as_millis() * 3);
const _: () =
    assert!(OPERATION_TIMEOUT.as_millis() < database::queries::outbox::HANDLING_MAX.as_millis());
const _: () = assert!(RESPONSE_BODY_MAX_BYTES > 0);
const _: () = assert!(RESPONSE_FRAMES_MAX > 0);
const _: () = assert!(HOOK_DELIVERY_BODY_MAX_BYTES > features::github::WEBHOOK_PAYLOAD_BYTES_MAX);
const _: () = assert!(HOOK_CURSOR_MAX_LEN > 0 && HOOK_CURSOR_MAX_LEN < URL_MAX_LEN);
const _: () = assert!(PULL_REQUESTS_PAGE_BODY_MAX_BYTES >= RESPONSE_BODY_MAX_BYTES);
const _: () = assert!(
    PULL_REQUESTS_OPERATION_TIMEOUT.as_millis() >= PULL_REQUESTS_REQUEST_TIMEOUT.as_millis()
);
const _: () = assert!(
    "/repos/".len()
        + database::types::GITHUB_LOGIN_MAX_LEN
        + 1
        + database::types::GITHUB_REPO_NAME_MAX_LEN
        + "/pulls?state=all&sort=updated&direction=desc&per_page=100&page=65535".len()
        <= URL_MAX_LEN
);
const _: () = assert!(TOKEN_CACHE_TTL.as_secs() > 0);
const _: () = assert!(TOKEN_CACHE_ENTRIES_MAX > 0);
const _: () = assert!(INSTALLATION_CACHE_ENTRIES_MAX > 0);
const _: () = assert!(INSTALLATIONS_MAX > 0);
const _: () = assert!(INSTALLATION_REPOS_PER_PAGE > 0 && INSTALLATION_REPOS_PER_PAGE <= 100);
const _: () = assert!(INSTALLATION_REPOS_PAGES_MAX > 0);
const _: () = assert!(ACCESSIBLE_REPOS_CACHE_TTL.as_secs() > 0);
const _: () = assert!(ACCESS_TOKEN_BYTES_MAX > 0);
const _: () = assert!(REPO_FILE_PATH_MAX_LEN > 0);
const _: () = assert!(REPO_FILE_REF_MAX_LEN > 0);
const _: () = assert!(
    "/repos/".len()
        + database::types::GITHUB_LOGIN_MAX_LEN
        + 1
        + database::types::GITHUB_REPO_NAME_MAX_LEN
        + "/contents/".len()
        + REPO_FILE_PATH_MAX_LEN * 3
        + "?ref=".len()
        + REPO_FILE_REF_MAX_LEN * 3
        <= URL_MAX_LEN
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scheme {
    Http,
    Https,
}

impl Scheme {
    const fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiBaseUrl {
    scheme: Scheme,
    host: String,
    port: u16,
    base_path: String,
    authority: String,
}

impl ApiBaseUrl {
    #[must_use]
    pub fn default_github() -> Self {
        DEFAULT_API_BASE_URL
            .parse()
            .unwrap_or_else(|error| unreachable!("DEFAULT_API_BASE_URL is valid: {error}"))
    }

    #[must_use]
    pub fn host_header(&self) -> &str {
        &self.authority
    }

    #[must_use]
    pub fn connect_authority(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    #[must_use]
    pub const fn is_https(&self) -> bool {
        matches!(self.scheme, Scheme::Https)
    }

    #[must_use]
    fn full_path(&self, suffix: &str) -> String {
        assert!(suffix.starts_with('/'));
        if self.base_path.is_empty() {
            suffix.to_owned()
        } else {
            format!("{}{suffix}", self.base_path)
        }
    }
}

impl std::fmt::Display for ApiBaseUrl {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}://{}{}", self.scheme.as_str(), self.authority, self.base_path)
    }
}

impl std::str::FromStr for ApiBaseUrl {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        if trimmed.len() > URL_MAX_LEN {
            return Err(format!("must be at most {URL_MAX_LEN} bytes"));
        }
        let (scheme, rest) = if let Some(rest) = trimmed.strip_prefix("https://") {
            (Scheme::Https, rest)
        } else if let Some(rest) = trimmed.strip_prefix("http://") {
            (Scheme::Http, rest)
        } else {
            return Err("must start with https:// or http://".to_owned());
        };
        if !rest.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err("must contain only printable ASCII characters".to_owned());
        }
        if rest.contains(['?', '#', '@', '\\']) {
            return Err("must not contain query, fragment, userinfo, or backslash".to_owned());
        }
        let (authority, path) = match rest.split_once('/') {
            Some((authority, path)) => (authority, format!("/{}", path.trim_end_matches('/'))),
            None => (rest, String::new()),
        };
        let base_path = if path == "/" { String::new() } else { path };
        if authority.is_empty() {
            return Err("missing host".to_owned());
        }
        let (host, port) = parse_host_port(authority, scheme.default_port())?;
        let canonical_authority =
            if port == scheme.default_port() { host.clone() } else { format!("{host}:{port}") };
        if http::header::HeaderValue::from_str(&canonical_authority).is_err() {
            return Err("invalid Host header".to_owned());
        }
        let parsed = Self { scheme, host, port, base_path, authority: canonical_authority };
        if http::Uri::try_from(parsed.full_path("/")).is_err() {
            return Err("invalid base path".to_owned());
        }
        if parsed.scheme == Scheme::Https {
            let server_host = parsed.host.trim_start_matches('[').trim_end_matches(']').to_owned();
            if rustls_pki_types::ServerName::try_from(server_host).is_err() {
                return Err("invalid TLS server name".to_owned());
            }
        }
        Ok(parsed)
    }
}

fn parse_host_port(authority: &str, default_port: u16) -> Result<(String, u16), String> {
    if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, rest)) = bracketed.split_once(']') else {
            return Err("unclosed IPv6 host bracket".to_owned());
        };
        if host.is_empty() {
            return Err("empty IPv6 host".to_owned());
        }
        let port = match rest {
            "" => default_port,
            with_colon => {
                let Some(port_text) = with_colon.strip_prefix(':') else {
                    return Err("invalid characters after IPv6 host".to_owned());
                };
                parse_nonzero_port(port_text)?
            },
        };
        return Ok((format!("[{host}]"), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port_text)) => {
            if host.is_empty() || host.contains(':') {
                return Err("invalid host".to_owned());
            }
            Ok((host.to_owned(), parse_nonzero_port(port_text)?))
        },
        None => Ok((authority.to_owned(), default_port)),
    }
}

fn parse_nonzero_port(raw: &str) -> Result<u16, String> {
    let port: u16 = raw.parse().map_err(|_| format!("invalid port '{raw}'"))?;
    if port == 0 {
        return Err("port must be non-zero".to_owned());
    }
    Ok(port)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailsBaseUrl(String);

impl DetailsBaseUrl {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for DetailsBaseUrl {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::str::FromStr for DetailsBaseUrl {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let parsed: ApiBaseUrl = raw.parse()?;
        Ok(Self(parsed.to_string()))
    }
}

#[derive(Debug)]
pub enum TransportError {
    TlsConfig(String),
    Transport(String),
    Timeout { after: std::time::Duration },
    NotPrivate,
    InvalidResponse(String),
    TooLarge { bytes_max: usize },
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TlsConfig(message) => write!(formatter, "TLS config error: {message}"),
            Self::Transport(message) => write!(formatter, "HTTP transport error: {message}"),
            Self::Timeout { after } => write!(formatter, "no answer within {after:?}"),
            Self::NotPrivate => formatter.write_str(
                "plain http is only for a private or in-cluster host, and this one is public",
            ),
            Self::InvalidResponse(message) => write!(formatter, "invalid HTTP response: {message}"),
            Self::TooLarge { bytes_max } => {
                write!(formatter, "invalid HTTP response: response body exceeded {bytes_max} bytes")
            },
        }
    }
}

impl std::error::Error for TransportError {}

pub struct TransportRequest<'a> {
    pub method: http::Method,
    pub path_and_query: &'a str,
    pub auth_header: Option<(http::HeaderName, http::HeaderValue)>,
    pub accept: &'static str,
    pub user_agent: &'static str,
    pub extra_headers: &'a [(http::HeaderName, http::HeaderValue)],
    pub json_body: Option<bytes::Bytes>,
}

struct PooledConnection {
    sender: hyper::client::conn::http1::SendRequest<http_body_util::Full<bytes::Bytes>>,
    _driver: AbortOnDrop,
    idle_since: tokio::time::Instant,
}

#[derive(Clone)]
pub struct HttpTransport {
    base_url: ApiBaseUrl,
    tls: Option<std::sync::Arc<rustls::ClientConfig>>,
    connect_timeout: std::time::Duration,
    request_timeout: std::time::Duration,
    response_body_max_bytes: usize,
    response_frames_max: usize,
    private_hosts_only: bool,
    pool: std::sync::Arc<std::sync::Mutex<Vec<PooledConnection>>>,
}

const fn min_duration(
    left: std::time::Duration,
    right: std::time::Duration,
) -> std::time::Duration {
    if left.as_nanos() <= right.as_nanos() { left } else { right }
}

enum FirstAttemptError {
    StaleSocket,
    Transport(TransportError),
}

enum AcquiredConnection {
    Pooled(PooledConnection),
    Fresh(PooledConnection),
}

impl std::fmt::Debug for HttpTransport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HttpTransport")
            .field("base_url", &self.base_url)
            .field("request_timeout", &self.request_timeout)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
enum SharedTlsState {
    Unloaded { ca_cert_file: Option<std::path::PathBuf> },
    Loaded(std::sync::Arc<rustls::ClientConfig>),
}

#[derive(Debug)]
pub struct SharedTls {
    state: SharedTlsState,
}

impl Default for SharedTls {
    fn default() -> Self {
        Self::new(None)
    }
}

impl SharedTls {
    #[must_use]
    pub fn new(ca_cert_file: Option<&std::path::Path>) -> Self {
        Self {
            state: SharedTlsState::Unloaded {
                ca_cert_file: ca_cert_file.map(std::path::Path::to_path_buf),
            },
        }
    }

    pub fn for_url(
        &mut self,
        url: &ApiBaseUrl,
    ) -> Result<Option<std::sync::Arc<rustls::ClientConfig>>, TransportError> {
        if !url.is_https() {
            return Ok(None);
        }
        match &self.state {
            SharedTlsState::Loaded(config) => Ok(Some(std::sync::Arc::clone(config))),
            SharedTlsState::Unloaded { ca_cert_file } => {
                let loaded = std::sync::Arc::new(load_tls_config(ca_cert_file.as_deref())?);
                self.state = SharedTlsState::Loaded(std::sync::Arc::clone(&loaded));
                Ok(Some(loaded))
            },
        }
    }
}

pub(crate) const fn is_private(address: std::net::IpAddr) -> bool {
    match address.to_canonical() {
        std::net::IpAddr::V4(v4) => {
            let [first, second, ..] = v4.octets();
            v4.is_private() || v4.is_loopback() || (first == 100 && second & 0xc0 == 64)
        },
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local(),
    }
}

const fn frames_max(response_body_max_bytes: usize) -> usize {
    let frames = response_body_max_bytes.div_ceil(256);
    if frames > RESPONSE_FRAMES_MAX { frames } else { RESPONSE_FRAMES_MAX }
}

pub struct TransportResponse {
    pub status: http::StatusCode,
    pub headers: http::HeaderMap,
    pub body: bytes::Bytes,
}

impl HttpTransport {
    pub fn new(
        base_url: ApiBaseUrl,
        ca_cert_file: Option<&std::path::Path>,
        request_timeout: std::time::Duration,
        response_body_max_bytes: usize,
    ) -> Result<Self, TransportError> {
        let mut tls = SharedTls::new(ca_cert_file);
        Self::new_with_tls(base_url, &mut tls, request_timeout, response_body_max_bytes)
    }

    pub fn new_with_tls(
        base_url: ApiBaseUrl,
        tls: &mut SharedTls,
        request_timeout: std::time::Duration,
        response_body_max_bytes: usize,
    ) -> Result<Self, TransportError> {
        assert!(!request_timeout.is_zero());
        assert!(response_body_max_bytes > 0);
        let tls_config = tls.for_url(&base_url)?;
        assert_eq!(base_url.is_https(), tls_config.is_some());
        let response_frames_max = frames_max(response_body_max_bytes);
        Ok(Self {
            base_url,
            tls: tls_config,
            connect_timeout: min_duration(CONNECT_TIMEOUT, request_timeout),
            request_timeout,
            response_body_max_bytes,
            response_frames_max,
            private_hosts_only: false,
            pool: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        })
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) const fn tls_config(&self) -> Option<&std::sync::Arc<rustls::ClientConfig>> {
        self.tls.as_ref()
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) const fn with_connect_timeout(mut self, timeout: std::time::Duration) -> Self {
        assert!(!timeout.is_zero());
        assert!(timeout.as_nanos() <= self.request_timeout.as_nanos());
        self.connect_timeout = timeout;
        self
    }

    #[must_use]
    pub const fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        assert!(!timeout.is_zero());
        self.request_timeout = timeout;
        self.connect_timeout = min_duration(CONNECT_TIMEOUT, timeout);
        self
    }

    #[must_use]
    const fn with_response_body_max(mut self, bytes_max: usize) -> Self {
        assert!(bytes_max > 0);
        self.response_body_max_bytes = bytes_max;
        self.response_frames_max = frames_max(bytes_max);
        self
    }

    #[must_use]
    pub const fn private_hosts_only(mut self) -> Self {
        self.private_hosts_only = true;
        self
    }

    #[must_use]
    pub const fn base_url(&self) -> &ApiBaseUrl {
        &self.base_url
    }

    pub async fn send(
        &self,
        request: TransportRequest<'_>,
    ) -> Result<(http::StatusCode, bytes::Bytes), TransportError> {
        let response = self.send_for_response(request).await?;
        Ok((response.status, response.body))
    }

    pub async fn send_for_response(
        &self,
        request: TransportRequest<'_>,
    ) -> Result<TransportResponse, TransportError> {
        assert!(request.path_and_query.starts_with('/'));
        let uri_path = self.base_url.full_path(request.path_and_query);
        let first = tokio::time::timeout(
            self.request_timeout,
            self.execute_first_attempt(&uri_path, &request),
        )
        .await
        .map_err(|_| TransportError::Timeout { after: self.request_timeout })?;
        match first {
            Ok(response) => Ok(response),
            Err(FirstAttemptError::StaleSocket) => tokio::time::timeout(
                self.request_timeout,
                self.execute_fresh_attempt(&uri_path, &request),
            )
            .await
            .map_err(|_| TransportError::Timeout { after: self.request_timeout })?,
            Err(FirstAttemptError::Transport(error)) => Err(error),
        }
    }

    fn build_http_request(
        &self,
        uri_path: &str,
        request: &TransportRequest<'_>,
    ) -> Result<http::Request<http_body_util::Full<bytes::Bytes>>, TransportError> {
        let mut builder = http::Request::builder()
            .method(request.method.clone())
            .uri(uri_path)
            .header(http::header::HOST, &self.base_url.authority)
            .header(http::header::ACCEPT, request.accept)
            .header(http::header::USER_AGENT, request.user_agent);
        if let Some((name, value)) = &request.auth_header {
            builder = builder.header(name, value);
        }
        for (name, value) in request.extra_headers {
            builder = builder.header(name, value);
        }
        let payload = match request.json_body.as_ref() {
            Some(bytes) => {
                builder = builder.header(http::header::CONTENT_TYPE, "application/json");
                bytes.clone()
            },
            None => bytes::Bytes::new(),
        };
        builder
            .body(http_body_util::Full::new(payload))
            .map_err(|error| TransportError::Transport(format!("request build failed: {error}")))
    }

    fn pop_pooled(&self) -> Option<PooledConnection> {
        let now = tokio::time::Instant::now();
        let mut guard = self.pool.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.retain(|conn| {
            !conn.sender.is_closed()
                && now.saturating_duration_since(conn.idle_since) < IDLE_CONNECTION_TTL
        });
        guard.pop()
    }

    fn return_pooled(&self, mut conn: PooledConnection) {
        if conn.sender.is_closed() {
            return;
        }
        conn.idle_since = tokio::time::Instant::now();
        let mut guard = self.pool.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.retain(|entry| !entry.sender.is_closed());
        if guard.len() < IDLE_CONNECTIONS_MAX {
            guard.push(conn);
        }
    }

    async fn connect(&self) -> Result<PooledConnection, TransportError> {
        tokio::time::timeout(self.connect_timeout, self.connect_inner())
            .await
            .map_err(|_| TransportError::Timeout { after: self.connect_timeout })?
    }

    async fn connect_inner(&self) -> Result<PooledConnection, TransportError> {
        let connect_host =
            self.base_url.host.trim_start_matches('[').trim_end_matches(']').to_owned();
        let addresses: Vec<std::net::SocketAddr> =
            tokio::net::lookup_host((connect_host.as_str(), self.base_url.port))
                .await
                .map_err(|error| TransportError::Transport(format!("connect failed: {error}")))?
                .collect();
        if addresses.is_empty() {
            return Err(TransportError::Transport(
                "connect failed: no resolved addresses".to_owned(),
            ));
        }
        if self.private_hosts_only && !addresses.iter().all(|found| is_private(found.ip())) {
            return Err(TransportError::NotPrivate);
        }
        let bounded = &addresses[..addresses.len().min(CONNECT_ADDRESSES_MAX)];
        let tcp = connect_tcp(bounded).await?;

        let (sender, driver) = if let Some(tls_config) = self.tls.as_ref() {
            let server_name = rustls_pki_types::ServerName::try_from(connect_host)
                .map_err(|error| TransportError::TlsConfig(format!("invalid host: {error}")))?;
            let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::clone(tls_config));
            let tls_stream = connector
                .connect(server_name, tcp)
                .await
                .map_err(|error| TransportError::Transport(format!("TLS handshake: {error}")))?;
            let io = hyper_util::rt::TokioIo::new(tls_stream);
            let (sender, conn) = hyper::client::conn::http1::handshake(io)
                .await
                .map_err(|error| TransportError::Transport(format!("HTTP handshake: {error}")))?;
            let driver = AbortOnDrop(tokio::spawn(async move {
                drop(conn.await);
            }));
            (sender, driver)
        } else {
            let io = hyper_util::rt::TokioIo::new(tcp);
            let (sender, conn) = hyper::client::conn::http1::handshake(io)
                .await
                .map_err(|error| TransportError::Transport(format!("HTTP handshake: {error}")))?;
            let driver = AbortOnDrop(tokio::spawn(async move {
                drop(conn.await);
            }));
            (sender, driver)
        };
        Ok(PooledConnection { sender, _driver: driver, idle_since: tokio::time::Instant::now() })
    }

    async fn acquire_connection(&self) -> Result<AcquiredConnection, TransportError> {
        while let Some(mut pooled) = self.pop_pooled() {
            if pooled.sender.ready().await.is_ok() {
                return Ok(AcquiredConnection::Pooled(pooled));
            }
            drop(pooled);
        }
        let fresh = self.connect().await?;
        Ok(AcquiredConnection::Fresh(fresh))
    }

    async fn execute_first_attempt(
        &self,
        uri_path: &str,
        request: &TransportRequest<'_>,
    ) -> Result<TransportResponse, FirstAttemptError> {
        let acquired = self.acquire_connection().await.map_err(FirstAttemptError::Transport)?;
        let (mut conn, reused) = match acquired {
            AcquiredConnection::Pooled(conn) => (conn, true),
            AcquiredConnection::Fresh(conn) => (conn, false),
        };
        let http_request =
            self.build_http_request(uri_path, request).map_err(FirstAttemptError::Transport)?;
        let response = match conn.sender.send_request(http_request).await {
            Ok(response) => response,
            Err(error) if reused && (error.is_closed() || error.is_incomplete_message()) => {
                drop(conn);
                return Err(FirstAttemptError::StaleSocket);
            },
            Err(error) => {
                return Err(FirstAttemptError::Transport(TransportError::Transport(format!(
                    "HTTP send: {error}"
                ))));
            },
        };
        self.read_response(conn, response).await.map_err(FirstAttemptError::Transport)
    }

    async fn execute_fresh_attempt(
        &self,
        uri_path: &str,
        request: &TransportRequest<'_>,
    ) -> Result<TransportResponse, TransportError> {
        let mut conn = self.connect().await?;
        let http_request = self.build_http_request(uri_path, request)?;
        let response = conn
            .sender
            .send_request(http_request)
            .await
            .map_err(|error| TransportError::Transport(format!("HTTP send: {error}")))?;
        self.read_response(conn, response).await
    }

    async fn read_response(
        &self,
        conn: PooledConnection,
        response: http::Response<hyper::body::Incoming>,
    ) -> Result<TransportResponse, TransportError> {
        let close_after = response_closes_connection(&response);
        let status = response.status();
        let (parts, mut incoming) = response.into_parts();
        let mut body = Vec::new();
        let mut frames: usize = 0;
        while let Some(frame) = incoming
            .frame()
            .await
            .transpose()
            .map_err(|error| TransportError::Transport(format!("body read: {error}")))?
        {
            frames += 1;
            if frames > self.response_frames_max {
                return Err(TransportError::InvalidResponse(format!(
                    "response exceeded {} HTTP frames",
                    self.response_frames_max
                )));
            }
            if let Some(chunk) = frame.data_ref() {
                if body.len().saturating_add(chunk.len()) > self.response_body_max_bytes {
                    return Err(TransportError::TooLarge {
                        bytes_max: self.response_body_max_bytes,
                    });
                }
                body.extend_from_slice(chunk);
            }
        }
        if close_after {
            drop(conn);
        } else {
            self.return_pooled(conn);
        }
        Ok(TransportResponse { status, headers: parts.headers, body: bytes::Bytes::from(body) })
    }
}

async fn connect_tcp(
    addresses: &[std::net::SocketAddr],
) -> Result<tokio::net::TcpStream, TransportError> {
    assert_ne!(addresses, []);
    assert!(addresses.len() <= CONNECT_ADDRESSES_MAX);
    let mut last_error = None;
    for &address in addresses {
        let socket = match address {
            std::net::SocketAddr::V4(_) => tokio::net::TcpSocket::new_v4(),
            std::net::SocketAddr::V6(_) => tokio::net::TcpSocket::new_v6(),
        };
        let socket = match socket {
            Ok(socket) => socket,
            Err(error) => {
                last_error = Some(error);
                continue;
            },
        };
        if let Err(error) = socket.set_keepalive(true) {
            tracing::debug!(%address, %error, "failed to enable TCP keepalive on outbound socket");
        }
        if let Err(error) = socket.set_nodelay(true) {
            tracing::debug!(%address, %error, "failed to enable TCP nodelay on outbound socket");
        }
        match socket.connect(address).await {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = Some(error),
        }
    }
    let error =
        last_error.unwrap_or_else(|| unreachable!("non-empty resolved addresses always attempt"));
    Err(TransportError::Transport(format!("connect failed: {error}")))
}

fn response_closes_connection(response: &http::Response<hyper::body::Incoming>) -> bool {
    if response.version() < http::Version::HTTP_11 {
        return true;
    }
    response.headers().get_all(http::header::CONNECTION).iter().any(|value| {
        value.to_str().map_or(true, |text| {
            text.split(',').any(|token| token.trim().eq_ignore_ascii_case("close"))
        })
    })
}

#[derive(Debug)]
pub enum GithubError {
    Jwt(crate::github::jwt::JwtError),
    TlsConfig(String),
    Transport(String),
    Timeout,
    HttpStatus { status: u16, body: String },
    InvalidResponse(String),
    ResponseTooLarge { bytes: Option<usize>, max_bytes: usize },
    AppNotInstalled { owner: String, repo: String },
}

impl GithubError {
    #[must_use]
    pub fn operator_summary(&self) -> String {
        match self {
            Self::Jwt(_) => "GitHub App authentication failed".to_owned(),
            Self::TlsConfig(_) => "GitHub TLS configuration error".to_owned(),
            Self::Transport(_) => "GitHub API transport error".to_owned(),
            Self::Timeout => "GitHub API request timed out".to_owned(),
            Self::HttpStatus { status, .. } => format!("GitHub API returned HTTP {status}"),
            Self::InvalidResponse(_) | Self::ResponseTooLarge { .. } => {
                "GitHub API returned an invalid response".to_owned()
            },
            Self::AppNotInstalled { owner, repo } => {
                format!("GitHub App is not installed on {owner}/{repo}")
            },
        }
    }
}

impl std::fmt::Display for GithubError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Jwt(error) => write!(formatter, "GitHub App JWT error: {error}"),
            Self::TlsConfig(message) => write!(formatter, "GitHub TLS config error: {message}"),
            Self::Transport(message) => write!(formatter, "GitHub API transport error: {message}"),
            Self::Timeout => formatter.write_str("GitHub API request timed out"),
            Self::HttpStatus { status, body } => {
                write!(formatter, "GitHub API returned HTTP {status}: {body}")
            },
            Self::InvalidResponse(message) => {
                write!(formatter, "invalid GitHub API response: {message}")
            },
            Self::ResponseTooLarge { bytes: Some(bytes), max_bytes } => write!(
                formatter,
                "invalid GitHub API response: repository file is {bytes} bytes, \
                 exceeding maximum {max_bytes}"
            ),
            Self::ResponseTooLarge { bytes: None, max_bytes } => write!(
                formatter,
                "invalid GitHub API response: response body exceeded {max_bytes} bytes"
            ),
            Self::AppNotInstalled { owner, repo } => {
                write!(formatter, "GitHub App is not installed on {owner}/{repo}")
            },
        }
    }
}

impl std::error::Error for GithubError {}

impl From<crate::github::jwt::JwtError> for GithubError {
    fn from(error: crate::github::jwt::JwtError) -> Self {
        Self::Jwt(error)
    }
}

impl From<TransportError> for GithubError {
    fn from(error: TransportError) -> Self {
        match error {
            TransportError::TlsConfig(message) => Self::TlsConfig(message),
            TransportError::Transport(message) => Self::Transport(message),
            TransportError::Timeout { .. } => Self::Timeout,
            TransportError::InvalidResponse(message) => Self::InvalidResponse(message),
            TransportError::TooLarge { bytes_max } => {
                Self::ResponseTooLarge { bytes: None, max_bytes: bytes_max }
            },
            TransportError::NotPrivate => Self::Transport(error.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoFileLookup {
    Found(String),
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoFileFetch {
    pub file: RepoFileLookup,
    pub refreshed_installation_id: Option<database::types::PositiveBigint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestState {
    Open,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestSnapshot {
    pub number: database::types::PositiveInteger,
    pub state: PullRequestState,
    pub merged: bool,
    pub draft: bool,
    pub author_login: Option<database::types::GithubActor>,
    pub head_sha: database::types::Commit,
    pub base_sha: database::types::Commit,
    pub head_repo_id: Option<database::types::PositiveBigint>,
    pub base_repo_id: database::types::PositiveBigint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullRequestLookup {
    Found(Box<PullRequestSnapshot>),
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestFetch {
    pub pull_request: PullRequestLookup,
    pub refreshed_installation_id: Option<database::types::PositiveBigint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckRunAnnotationLevel {
    Notice,
    Warning,
    Failure,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CheckRunAnnotation {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_column: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    pub annotation_level: CheckRunAnnotationLevel,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CheckRunOutput {
    pub title: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Vec<CheckRunAnnotation>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CheckRunState {
    Queued,
    InProgress {
        #[serde(skip_serializing_if = "Option::is_none")]
        started_at: Option<String>,
    },
    Completed {
        #[serde(skip_serializing_if = "Option::is_none")]
        started_at: Option<String>,
        completed_at: String,
        conclusion: features::github::CheckRunConclusion,
    },
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CreateCheckRunRequest {
    pub name: String,
    pub head_sha: String,
    pub external_id: String,
    pub details_url: String,
    #[serde(flatten)]
    pub state: CheckRunState,
    pub output: CheckRunOutput,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct UpdateCheckRunRequest {
    pub name: String,
    pub details_url: String,
    #[serde(flatten)]
    pub state: CheckRunState,
    pub output: CheckRunOutput,
}

#[derive(serde::Deserialize)]
struct AccessTokenResponse {
    token: String,
}

#[derive(serde::Deserialize)]
struct CheckRunResponse {
    id: i64,
}

#[derive(serde::Deserialize)]
struct CommitCheckRunsResponse {
    check_runs: Vec<ListedCheckRunResponse>,
}

#[derive(serde::Deserialize)]
struct ListedCheckRunApp {
    id: i64,
}

#[derive(serde::Deserialize)]
struct ListedCheckRunResponse {
    id: i64,
    #[serde(default)]
    external_id: Option<String>,
    #[serde(default)]
    app: Option<ListedCheckRunApp>,
}

#[derive(serde::Deserialize)]
struct RepoInstallationResponse {
    id: i64,
}

#[derive(serde::Deserialize)]
struct IssueStatusResponse {
    state: String,
    closed_at: Option<String>,
}

#[derive(serde::Deserialize)]
struct PullRequestUserResponse {
    login: String,
}

#[derive(serde::Deserialize)]
struct PullRequestRepoResponse {
    id: i64,
}

#[derive(serde::Deserialize)]
struct PullRequestRefResponse {
    sha: String,
    #[serde(default)]
    repo: Option<PullRequestRepoResponse>,
}

#[derive(serde::Deserialize)]
struct PullRequestResponse {
    number: i64,
    state: String,
    #[serde(default)]
    merged: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    user: Option<PullRequestUserResponse>,
    head: PullRequestRefResponse,
    base: PullRequestRefResponse,
}

#[derive(serde::Deserialize)]
struct TrackedIssueResponse {
    data: Option<TrackedIssueData>,
    #[serde(default)]
    errors: Vec<GraphqlError>,
}

#[derive(serde::Deserialize)]
struct GraphqlError {
    message: String,
}

#[derive(serde::Deserialize)]
struct TrackedIssueData {
    repository: Option<TrackedRepository>,
}

#[derive(serde::Deserialize)]
struct TrackedRepository {
    issue: Option<TrackedIssueNode>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrackedIssueNode {
    state: String,
    closed_by_pull_requests_references: ClosingPullRequests,
}

#[derive(serde::Deserialize)]
struct ClosingPullRequests {
    nodes: Vec<Option<ClosingPullRequestNode>>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClosingPullRequestNode {
    number: i32,
    state: String,
    merged_at: Option<String>,
    #[serde(default)]
    merge_commit: Option<MergeCommit>,
    repository: RepositoryName,
}

#[derive(serde::Deserialize)]
struct MergeCommit {
    oid: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepositoryName {
    name_with_owner: String,
}

const TRACKED_ISSUE_QUERY: &str = "query($owner: String!, $repo: String!, $number: Int!) { \
     repository(owner: $owner, name: $repo) { issue(number: $number) { state \
     closedByPullRequestsReferences(first: 50, includeClosedPrs: true) { \
     nodes { number state mergedAt mergeCommit { oid } \
     repository { nameWithOwner } } } } } }";

#[derive(serde::Deserialize)]
struct CompareResponse {
    status: String,
}

#[derive(serde::Deserialize)]
struct CreatedIssueResponse {
    number: i64,
    html_url: String,
}

#[derive(serde::Deserialize)]
struct HookDeliveryResponse {
    repository_id: Option<i64>,
    id: u64,
    guid: String,
    delivered_at: String,
    status_code: Option<i64>,
    event: String,
    action: Option<String>,
}

#[derive(serde::Deserialize)]
struct HookDeliveryRequest {
    payload: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(serde::Deserialize)]
struct HookDeliveryDetailResponse {
    id: u64,
    request: HookDeliveryRequest,
}

#[derive(Default)]
enum PullRequestUserField {
    #[default]
    Missing,
    Null,
    User(PullRequestUserResponse),
}

fn deserialize_pull_request_user<'de, D>(deserializer: D) -> Result<PullRequestUserField, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let parsed: Option<PullRequestUserResponse> = serde::Deserialize::deserialize(deserializer)?;
    Ok(match parsed {
        Some(user) => PullRequestUserField::User(user),
        None => PullRequestUserField::Null,
    })
}

#[derive(serde::Deserialize)]
struct PullRequestSummaryResponse {
    number: i64,
    state: String,
    #[serde(default)]
    merged_at: Option<String>,
    updated_at: String,
    #[serde(default, deserialize_with = "deserialize_pull_request_user")]
    user: PullRequestUserField,
}

#[derive(serde::Deserialize)]
struct AppInstallationSummary {
    id: i64,
    #[serde(default)]
    suspended_at: Option<serde_json::Value>,
}

#[derive(serde::Deserialize)]
struct RepoOwnerResponse {
    login: String,
}

#[derive(serde::Deserialize)]
struct RepoResponse {
    id: i64,
    name: String,
    owner: RepoOwnerResponse,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    disabled: bool,
}

#[derive(serde::Deserialize)]
struct InstallationReposResponse {
    #[serde(default)]
    total_count: Option<u64>,
    repositories: Vec<RepoResponse>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoInstallation {
    Installed(database::types::PositiveBigint),
    NotInstalled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoIdLookup {
    Found(database::types::PositiveBigint),
    NotVisible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreatedCheckRun {
    pub check_run_id: database::types::PositiveBigint,
    pub refreshed_installation_id: Option<database::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedCheckRun {
    pub id: database::types::PositiveBigint,
    pub external_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitCheckRuns {
    pub check_runs: Vec<ListedCheckRun>,
    pub refreshed_installation_id: Option<database::types::PositiveBigint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InitialInstallation {
    FromHint(database::types::PositiveBigint),
    FromCache(database::types::PositiveBigint),
    FreshlyResolved(database::types::PositiveBigint),
}

impl InitialInstallation {
    const fn id(self) -> database::types::PositiveBigint {
        match self {
            Self::FromHint(id) | Self::FromCache(id) | Self::FreshlyResolved(id) => id,
        }
    }

    const fn refreshed_id(self) -> Option<database::types::PositiveBigint> {
        match self {
            Self::FromHint(_) => None,
            Self::FromCache(id) | Self::FreshlyResolved(id) => Some(id),
        }
    }

    const fn can_refresh_on_auth_failure(self) -> bool {
        match self {
            Self::FromHint(_) | Self::FromCache(_) => true,
            Self::FreshlyResolved(_) => false,
        }
    }
}

struct CachedToken {
    token: zeroize::Zeroizing<String>,
    expires_at: tokio::time::Instant,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct RepoCacheKey {
    owner_lower: String,
    repo_lower: String,
}

impl RepoCacheKey {
    fn new(owner: &database::types::GithubLogin, repo: &database::types::GithubRepoName) -> Self {
        Self {
            owner_lower: owner.as_str().to_ascii_lowercase(),
            repo_lower: repo.as_str().to_ascii_lowercase(),
        }
    }
}

struct CachedRepoValue<T> {
    value: T,
    cached_at: tokio::time::Instant,
}

struct BoundedRepoCache<K, T, const MAX_ENTRIES: usize> {
    entries: std::collections::BTreeMap<K, CachedRepoValue<T>>,
}

impl<K: Ord + Clone, T, const MAX_ENTRIES: usize> BoundedRepoCache<K, T, MAX_ENTRIES> {
    const fn new() -> Self {
        const {
            assert!(MAX_ENTRIES > 0);
        }
        Self { entries: std::collections::BTreeMap::new() }
    }

    fn get(&self, key: &K) -> Option<T>
    where
        T: Copy,
    {
        assert!(self.entries.len() <= MAX_ENTRIES);
        self.entries.get(key).map(|entry| entry.value)
    }

    fn insert(&mut self, key: K, value: T, now: tokio::time::Instant) {
        assert!(self.entries.len() <= MAX_ENTRIES);
        if !self.entries.contains_key(&key) && self.entries.len() == MAX_ENTRIES {
            let oldest_key =
                self.entries.iter().min_by_key(|(_, entry)| entry.cached_at).map_or_else(
                    || unreachable!("non-empty bounded repo cache always has an oldest entry"),
                    |(entry_key, _)| entry_key.clone(),
                );
            let removed = self.entries.remove(&oldest_key);
            assert!(removed.is_some());
        }
        self.entries.insert(key, CachedRepoValue { value, cached_at: now });
        assert!(!self.entries.is_empty());
        assert!(self.entries.len() <= MAX_ENTRIES);
    }

    fn remove(&mut self, key: &K) -> Option<T> {
        assert!(self.entries.len() <= MAX_ENTRIES);
        let removed = self.entries.remove(key).map(|entry| entry.value);
        assert!(self.entries.len() <= MAX_ENTRIES);
        removed
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

type RepoLookupCache =
    BoundedRepoCache<RepoCacheKey, database::types::PositiveBigint, INSTALLATION_CACHE_ENTRIES_MAX>;

type RepoTokenSlot =
    std::sync::Arc<tokio::sync::OnceCell<std::sync::Arc<zeroize::Zeroizing<String>>>>;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct RepoTokenKey {
    installation_id: database::types::PositiveBigint,
    repository_lower: String,
}

impl RepoTokenKey {
    fn new(
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
    ) -> Self {
        Self { installation_id, repository_lower: repository.as_str().to_ascii_lowercase() }
    }
}

struct RepoToken {
    key: RepoTokenKey,
    bearer: std::sync::Arc<zeroize::Zeroizing<String>>,
}

type RepoTokenCache = BoundedRepoCache<RepoTokenKey, RepoTokenSlot, TOKEN_CACHE_ENTRIES_MAX>;

impl RepoTokenCache {
    fn slot(&mut self, key: RepoTokenKey, now: tokio::time::Instant) -> RepoTokenSlot {
        assert!(self.entries.len() <= TOKEN_CACHE_ENTRIES_MAX);
        if let Some(entry) = self.entries.get(&key)
            && now - entry.cached_at < TOKEN_CACHE_TTL
        {
            return std::sync::Arc::clone(&entry.value);
        }
        self.entries.retain(|_, entry| now - entry.cached_at < TOKEN_CACHE_TTL);
        let slot = RepoTokenSlot::default();
        self.insert(key, std::sync::Arc::clone(&slot), now);
        slot
    }

    fn remove_rejected(&mut self, rejected: &RepoToken) {
        if let Some(entry) = self.entries.get(&rejected.key)
            && entry
                .value
                .get()
                .is_some_and(|token| std::sync::Arc::ptr_eq(token, &rejected.bearer))
        {
            self.remove(&rejected.key);
        }
    }
}

#[derive(Clone, Copy)]
enum InstallationTokenScope {
    ChecksWrite,
    MetadataRead,
}

impl InstallationTokenScope {
    const fn permission(self) -> (&'static str, &'static str) {
        match self {
            Self::ChecksWrite => ("checks", "write"),
            Self::MetadataRead => ("metadata", "read"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum RepoTokenScope {
    ContentsRead,
    DiscussionsRead,
    IssuesRead,
    IssuesWrite,
    PullRequestsRead,
    IssuesAndPullRequestsRead,
}

impl RepoTokenScope {
    const fn permissions(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::ContentsRead => &[("contents", "read")],
            Self::DiscussionsRead => &[("discussions", "read")],
            Self::IssuesRead => &[("issues", "read")],
            Self::IssuesWrite => &[("issues", "write")],
            Self::PullRequestsRead => &[("pull_requests", "read")],
            Self::IssuesAndPullRequestsRead => &[("issues", "read"), ("pull_requests", "read")],
        }
    }
}

#[derive(Clone, Copy)]
enum TokenInvalidation {
    BeforeInstallationLookup,
    OnInstallationChange,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokenOrigin {
    Cached,
    Minted,
}

fn encode_json_body<Req: serde::Serialize>(payload: &Req) -> Result<bytes::Bytes, GithubError> {
    let encoded = serde_json::to_vec(payload)
        .map(bytes::Bytes::from)
        .map_err(|error| GithubError::Transport(format!("JSON encode failed: {error}")))?;
    assert!(!encoded.is_empty());
    Ok(encoded)
}

struct CachedAccessibleRepos {
    repos: Vec<features::github::AccessibleRepo>,
    expires_at: tokio::time::Instant,
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CheckRunLockKey {
    Job(i64),
    Run(i64),
    MachineMinutes(i64),
}

impl From<features::github::CheckRunTarget> for CheckRunLockKey {
    fn from(target: features::github::CheckRunTarget) -> Self {
        match target {
            features::github::CheckRunTarget::Job(job_id) => Self::Job(*job_id),
            features::github::CheckRunTarget::Run(run_id) => Self::Run(*run_id),
            features::github::CheckRunTarget::MachineMinutes(run_id) => {
                Self::MachineMinutes(*run_id)
            },
        }
    }
}

#[derive(Clone)]
pub struct Client {
    app_id: database::types::PositiveBigint,
    private_key: crate::github::jwt::AppPrivateKey,
    transport: HttpTransport,
    details_base_url: DetailsBaseUrl,
    cached_jwt: std::sync::Arc<tokio::sync::Mutex<Option<CachedToken>>>,
    check_tokens: std::sync::Arc<tokio::sync::Mutex<std::collections::BTreeMap<i64, CachedToken>>>,
    metadata_tokens:
        std::sync::Arc<tokio::sync::Mutex<std::collections::BTreeMap<i64, CachedToken>>>,
    issue_tokens: std::sync::Arc<tokio::sync::Mutex<RepoTokenCache>>,
    issue_write_tokens: std::sync::Arc<tokio::sync::Mutex<RepoTokenCache>>,
    contents_tokens: std::sync::Arc<tokio::sync::Mutex<RepoTokenCache>>,
    clone_tokens: std::sync::Arc<tokio::sync::Mutex<RepoTokenCache>>,
    discussion_tokens: std::sync::Arc<tokio::sync::Mutex<RepoTokenCache>>,
    pull_request_tokens: std::sync::Arc<tokio::sync::Mutex<RepoTokenCache>>,
    tracking_tokens: std::sync::Arc<tokio::sync::Mutex<RepoTokenCache>>,
    installation_ids: std::sync::Arc<tokio::sync::Mutex<RepoLookupCache>>,
    check_run_locks: std::sync::Arc<
        std::sync::Mutex<
            std::collections::BTreeMap<CheckRunLockKey, std::sync::Weak<tokio::sync::Mutex<()>>>,
        >,
    >,
    repo_ids: std::sync::Arc<tokio::sync::Mutex<RepoLookupCache>>,
    accessible_repos: std::sync::Arc<tokio::sync::Mutex<Option<CachedAccessibleRepos>>>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GithubClient")
            .field("app_id", &*self.app_id)
            .field("api_base", self.transport.base_url())
            .field("details_base_url", &self.details_base_url)
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn new(
        app_id: database::types::PositiveBigint,
        private_key: crate::github::jwt::AppPrivateKey,
        api_base: ApiBaseUrl,
        details_base_url: DetailsBaseUrl,
        ca_cert_file: Option<&std::path::Path>,
    ) -> Result<Self, GithubError> {
        let transport =
            HttpTransport::new(api_base, ca_cert_file, REQUEST_TIMEOUT, RESPONSE_BODY_MAX_BYTES)?;
        Ok(Self {
            app_id,
            private_key,
            transport,
            details_base_url,
            cached_jwt: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
            check_tokens: std::sync::Arc::new(tokio::sync::Mutex::new(
                std::collections::BTreeMap::new(),
            )),
            metadata_tokens: std::sync::Arc::new(tokio::sync::Mutex::new(
                std::collections::BTreeMap::new(),
            )),
            issue_tokens: std::sync::Arc::new(tokio::sync::Mutex::new(RepoTokenCache::new())),
            issue_write_tokens: std::sync::Arc::new(tokio::sync::Mutex::new(RepoTokenCache::new())),
            contents_tokens: std::sync::Arc::new(tokio::sync::Mutex::new(RepoTokenCache::new())),
            clone_tokens: std::sync::Arc::new(tokio::sync::Mutex::new(RepoTokenCache::new())),
            discussion_tokens: std::sync::Arc::new(tokio::sync::Mutex::new(RepoTokenCache::new())),
            pull_request_tokens: std::sync::Arc::new(
                tokio::sync::Mutex::new(RepoTokenCache::new()),
            ),
            tracking_tokens: std::sync::Arc::new(tokio::sync::Mutex::new(RepoTokenCache::new())),
            installation_ids: std::sync::Arc::new(tokio::sync::Mutex::new(BoundedRepoCache::new())),
            check_run_locks: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::BTreeMap::new(),
            )),
            repo_ids: std::sync::Arc::new(tokio::sync::Mutex::new(BoundedRepoCache::new())),
            accessible_repos: std::sync::Arc::new(tokio::sync::Mutex::new(None)),
        })
    }

    pub(crate) async fn lock_check_run_target(
        &self,
        target: features::github::CheckRunTarget,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        let key = CheckRunLockKey::from(target);
        let mutex = {
            let mut guard =
                self.check_run_locks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.len() >= JOB_LOCKS_PRUNE_THRESHOLD {
                guard.retain(|_, weak| weak.strong_count() > 0);
            }
            if let Some(existing) = guard.get(&key).and_then(std::sync::Weak::upgrade) {
                existing
            } else {
                let created = std::sync::Arc::new(tokio::sync::Mutex::new(()));
                guard.insert(key, std::sync::Arc::downgrade(&created));
                created
            }
        };
        mutex.lock_owned().await
    }

    async fn get_or_sign_jwt(&self) -> Result<zeroize::Zeroizing<String>, GithubError> {
        let now = tokio::time::Instant::now();
        let mut guard = self.cached_jwt.lock().await;
        if let Some(entry) = guard.as_ref()
            && entry.expires_at > now
        {
            return Ok(entry.token.clone());
        }
        let token = self.private_key.sign_jwt_now(self.app_id)?;
        *guard = Some(CachedToken { token: token.clone(), expires_at: now + JWT_CACHE_TTL });
        Ok(token)
    }

    #[must_use]
    pub const fn details_base_url(&self) -> &DetailsBaseUrl {
        &self.details_base_url
    }

    pub async fn resolve_repo_installation(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
    ) -> Result<RepoInstallation, GithubError> {
        let key = RepoCacheKey::new(owner, repo);
        let cached = self.installation_ids.lock().await.get(&key);
        if let Some(installation_id) = cached {
            return Ok(RepoInstallation::Installed(installation_id));
        }
        self.refresh_repo_installation(owner, repo).await
    }

    pub async fn refresh_repo_installation(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
    ) -> Result<RepoInstallation, GithubError> {
        let key = RepoCacheKey::new(owner, repo);
        let evicted = self.installation_ids.lock().await.remove(&key);
        if let Some(old_installation_id) = evicted {
            self.evict_all_cached_tokens(old_installation_id).await;
        }
        self.lookup_repo_installation(owner, repo).await
    }

    async fn lookup_repo_installation(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
    ) -> Result<RepoInstallation, GithubError> {
        let key = RepoCacheKey::new(owner, repo);
        let jwt = self.get_or_sign_jwt().await?;
        let path = format!("/repos/{}/{}/installation", owner.as_str(), repo.as_str());
        let response: RepoInstallationResponse = match self.send_get(&path, jwt.as_str()).await {
            Ok(response) => response,
            Err(GithubError::HttpStatus { status: 404, .. }) => {
                return Ok(RepoInstallation::NotInstalled);
            },
            Err(error) => return Err(error),
        };
        let installation_id =
            database::types::PositiveBigint::try_from(response.id).map_err(|_| {
                GithubError::InvalidResponse(format!(
                    "installation id {} is not positive",
                    response.id
                ))
            })?;
        let now = tokio::time::Instant::now();
        self.installation_ids.lock().await.insert(key, installation_id, now);
        Ok(RepoInstallation::Installed(installation_id))
    }

    pub async fn evict_cached_installation(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
    ) {
        let key = RepoCacheKey::new(owner, repo);
        self.installation_ids.lock().await.remove(&key);
    }

    pub async fn resolve_repo_id(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        installation_id: database::types::PositiveBigint,
    ) -> Result<RepoIdLookup, GithubError> {
        let key = RepoCacheKey::new(owner, repo);
        let cached = self.repo_ids.lock().await.get(&key);
        if let Some(github_repo_id) = cached {
            return Ok(RepoIdLookup::Found(github_repo_id));
        }
        self.refresh_repo_id(owner, repo, installation_id).await
    }

    pub async fn refresh_repo_id(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        installation_id: database::types::PositiveBigint,
    ) -> Result<RepoIdLookup, GithubError> {
        let key = RepoCacheKey::new(owner, repo);
        self.repo_ids.lock().await.remove(&key);
        let path = format!("/repos/{}/{}", owner.as_str(), repo.as_str());
        let response: RepoResponse = match tokio::time::timeout(
            OPERATION_TIMEOUT,
            self.send_with_scoped_token(
                installation_id,
                InstallationTokenScope::MetadataRead,
                http::Method::GET,
                &path,
                None,
            ),
        )
        .await
        .map_err(|_| GithubError::Timeout)?
        {
            Ok(response) => response,
            Err(GithubError::HttpStatus { status: 404, .. }) => {
                return Ok(RepoIdLookup::NotVisible);
            },
            Err(error) => return Err(error),
        };
        let github_repo_id =
            database::types::PositiveBigint::try_from(response.id).map_err(|_| {
                GithubError::InvalidResponse(format!(
                    "repository id {} is not positive",
                    response.id
                ))
            })?;
        let now = tokio::time::Instant::now();
        self.repo_ids.lock().await.insert(key, github_repo_id, now);
        Ok(RepoIdLookup::Found(github_repo_id))
    }

    pub async fn evict_cached_repo_id(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
    ) {
        let key = RepoCacheKey::new(owner, repo);
        self.repo_ids.lock().await.remove(&key);
    }

    pub async fn clear_accessible_repos_cache(&self) {
        let mut guard = self.accessible_repos.lock().await;
        *guard = None;
    }

    pub async fn list_accessible_repos(
        &self,
    ) -> Result<Vec<features::github::AccessibleRepo>, GithubError> {
        let now = tokio::time::Instant::now();
        {
            let guard = self.accessible_repos.lock().await;
            if let Some(cached) = guard.as_ref()
                && cached.expires_at > now
            {
                return Ok(cached.repos.clone());
            }
        }
        let repos = tokio::time::timeout(OPERATION_TIMEOUT, self.list_accessible_repos_uncached())
            .await
            .map_err(|_| GithubError::Timeout)??;
        let mut guard = self.accessible_repos.lock().await;
        *guard = Some(CachedAccessibleRepos {
            repos: repos.clone(),
            expires_at: tokio::time::Instant::now() + ACCESSIBLE_REPOS_CACHE_TTL,
        });
        Ok(repos)
    }

    async fn list_accessible_repos_uncached(
        &self,
    ) -> Result<Vec<features::github::AccessibleRepo>, GithubError> {
        let jwt = self.get_or_sign_jwt().await?;
        let path = format!("/app/installations?per_page={INSTALLATIONS_MAX}");
        let installations: Vec<AppInstallationSummary> = self.send_get(&path, jwt.as_str()).await?;
        let mut repos = Vec::new();
        let mut seen_repo_ids = std::collections::BTreeSet::new();
        for installation in installations.into_iter().take(INSTALLATIONS_MAX) {
            if installation.suspended_at.is_some() {
                continue;
            }
            let installation_id = database::types::PositiveBigint::try_from(installation.id)
                .map_err(|_| {
                    GithubError::InvalidResponse(format!(
                        "installation id {} is not positive",
                        installation.id
                    ))
                })?;
            let mut installation_seen: u64 = 0;
            for page in 1..=INSTALLATION_REPOS_PAGES_MAX {
                let page_path = format!(
                    "/installation/repositories?per_page={INSTALLATION_REPOS_PER_PAGE}&page={page}"
                );
                let response: InstallationReposResponse = match self
                    .send_with_scoped_token(
                        installation_id,
                        InstallationTokenScope::MetadataRead,
                        http::Method::GET,
                        &page_path,
                        None,
                    )
                    .await
                {
                    Ok(response) => response,
                    Err(GithubError::HttpStatus { status: 404, .. }) => break,
                    Err(error) => return Err(error),
                };
                let page_count = response.repositories.len();
                installation_seen =
                    installation_seen.saturating_add(u64::try_from(page_count).unwrap_or(u64::MAX));
                for item in response.repositories {
                    if item.disabled {
                        continue;
                    }
                    if repos.len() >= features::github::ACCESSIBLE_REPOS_MAX {
                        break;
                    }
                    let parsed = parse_accessible_repo(item, installation_id)?;
                    if seen_repo_ids.insert(*parsed.github_repo_id) {
                        repos.push(parsed);
                    }
                }
                let reached_total =
                    response.total_count.is_some_and(|total| installation_seen >= total);
                if repos.len() >= features::github::ACCESSIBLE_REPOS_MAX
                    || page_count < INSTALLATION_REPOS_PER_PAGE
                    || reached_total
                {
                    break;
                }
            }
            if repos.len() >= features::github::ACCESSIBLE_REPOS_MAX {
                break;
            }
        }
        assert!(repos.len() <= features::github::ACCESSIBLE_REPOS_MAX);
        repos.sort_by(|left, right| {
            left.archived
                .cmp(&right.archived)
                .then_with(|| {
                    left.github_owner
                        .as_str()
                        .to_ascii_lowercase()
                        .cmp(&right.github_owner.as_str().to_ascii_lowercase())
                })
                .then_with(|| {
                    left.github_repo
                        .as_str()
                        .to_ascii_lowercase()
                        .cmp(&right.github_repo.as_str().to_ascii_lowercase())
                })
        });
        Ok(repos)
    }

    async fn initial_installation_id(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint: Option<database::types::PositiveBigint>,
    ) -> Result<InitialInstallation, GithubError> {
        if let Some(hint_id) = hint {
            return Ok(InitialInstallation::FromHint(hint_id));
        }
        let key = RepoCacheKey::new(owner, repo);
        let cached = self.installation_ids.lock().await.get(&key);
        if let Some(installation_id) = cached {
            return Ok(InitialInstallation::FromCache(installation_id));
        }
        match self.refresh_repo_installation(owner, repo).await? {
            RepoInstallation::Installed(id) => Ok(InitialInstallation::FreshlyResolved(id)),
            RepoInstallation::NotInstalled => Err(GithubError::AppNotInstalled {
                owner: owner.as_str().to_owned(),
                repo: repo.as_str().to_owned(),
            }),
        }
    }

    async fn with_installation_refresh<T, Op, Fut>(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        invalidation: TokenInvalidation,
        mut operation: Op,
    ) -> Result<(T, Option<database::types::PositiveBigint>), GithubError>
    where
        Op: FnMut(database::types::PositiveBigint) -> Fut,
        Fut: Future<Output = Result<T, GithubError>>,
    {
        let initial = self.initial_installation_id(owner, repo, hint_installation_id).await?;
        let installation_id = initial.id();
        let (value, refreshed_id) = match operation(installation_id).await {
            Ok(value) => (value, initial.refreshed_id()),
            Err(error @ GithubError::HttpStatus { status: 401 | 404, .. })
                if initial.can_refresh_on_auth_failure() =>
            {
                let installation = match invalidation {
                    TokenInvalidation::BeforeInstallationLookup => {
                        self.evict_all_cached_tokens(installation_id).await;
                        self.refresh_repo_installation(owner, repo).await?
                    },
                    TokenInvalidation::OnInstallationChange => {
                        self.evict_cached_installation(owner, repo).await;
                        let found = self.lookup_repo_installation(owner, repo).await?;
                        if found != RepoInstallation::Installed(installation_id) {
                            self.evict_all_cached_tokens(installation_id).await;
                        }
                        found
                    },
                };
                match installation {
                    RepoInstallation::Installed(fresh_id) if fresh_id != installation_id => {
                        let value = operation(fresh_id).await?;
                        (value, Some(fresh_id))
                    },
                    RepoInstallation::Installed(_) => return Err(error),
                    RepoInstallation::NotInstalled => {
                        return Err(GithubError::AppNotInstalled {
                            owner: owner.as_str().to_owned(),
                            repo: repo.as_str().to_owned(),
                        });
                    },
                }
            },
            Err(error) => return Err(error),
        };
        if let Some(hint_id) = hint_installation_id {
            assert_ne!(refreshed_id, Some(hint_id));
        } else {
            assert!(refreshed_id.is_some());
        }
        Ok((value, refreshed_id))
    }

    async fn mint_repo_scoped_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        scope: RepoTokenScope,
    ) -> Result<zeroize::Zeroizing<String>, GithubError> {
        let jwt = self.get_or_sign_jwt().await?;
        let path = format!("/app/installations/{}/access_tokens", *installation_id);
        let permissions: std::collections::BTreeMap<&str, &str> =
            scope.permissions().iter().copied().collect();
        assert!(!permissions.is_empty());
        let body = serde_json::json!({
            "repositories": [repository.as_str()],
            "permissions": permissions
        });
        let response: AccessTokenResponse =
            self.send_json(http::Method::POST, &path, jwt.as_str(), &body).await?;
        parse_access_token(response.token)
    }

    pub async fn mint_clone_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
    ) -> Result<zeroize::Zeroizing<String>, GithubError> {
        let minted = self
            .get_or_mint_in_cache(
                &self.clone_tokens,
                installation_id,
                repository,
                RepoTokenScope::ContentsRead,
            )
            .await;
        match minted {
            Ok((token, _)) => Ok((*token.bearer).clone()),
            Err(error @ GithubError::HttpStatus { status: 401 | 404, .. }) => {
                let key = RepoTokenKey::new(installation_id, repository);
                drop(self.clone_tokens.lock().await.remove(&key));
                Err(error)
            },
            Err(error) => Err(error),
        }
    }

    pub async fn mint_clone_token_for_repo(
        &self,
        owner: &database::types::GithubLogin,
        repository: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
    ) -> Result<features::github::MintedCloneToken, GithubError> {
        tokio::time::timeout(
            OPERATION_TIMEOUT,
            self.mint_clone_token_for_repo_inner(owner, repository, hint_installation_id),
        )
        .await
        .map_err(|_| GithubError::Timeout)?
    }

    async fn mint_clone_token_for_repo_inner(
        &self,
        owner: &database::types::GithubLogin,
        repository: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
    ) -> Result<features::github::MintedCloneToken, GithubError> {
        let (token, refreshed_installation_id) = self
            .with_installation_refresh(
                owner,
                repository,
                hint_installation_id,
                TokenInvalidation::BeforeInstallationLookup,
                |installation_id| self.mint_clone_token(installation_id, repository),
            )
            .await?;
        Ok(features::github::MintedCloneToken { token, refreshed_installation_id })
    }

    pub async fn fetch_issue_state(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> Result<features::insights::IssueState, GithubError> {
        tokio::time::timeout(
            OPERATION_TIMEOUT,
            self.fetch_issue_state_inner(owner, repo, hint_installation_id, issue_number),
        )
        .await
        .map_err(|_| GithubError::Timeout)?
    }

    async fn fetch_issue_state_inner(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> Result<features::insights::IssueState, GithubError> {
        let path = format!("/repos/{}/{}/issues/{}", owner.as_str(), repo.as_str(), *issue_number);
        let (response, _) = self
            .with_installation_refresh(
                owner,
                repo,
                hint_installation_id,
                TokenInvalidation::OnInstallationChange,
                |installation_id| self.get_issue_with_token(installation_id, repo, &path),
            )
            .await?;
        parse_issue_status_response(response)
    }

    pub async fn track_issue(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> Result<features::fixes::tracking::TrackedIssue, GithubError> {
        let payload = serde_json::json!({
            "query": TRACKED_ISSUE_QUERY,
            "variables": {
                "owner": owner.as_str(), "repo": repo.as_str(), "number": *issue_number
            }
        });
        let asked = self.with_installation_refresh(
            owner,
            repo,
            hint_installation_id,
            TokenInvalidation::OnInstallationChange,
            |installation_id| self.post_tracking_query(installation_id, repo, &payload),
        );
        let (response, _) = tokio::time::timeout(OPERATION_TIMEOUT, asked)
            .await
            .map_err(|_| GithubError::Timeout)??;
        parse_tracked_issue(response, owner, repo)
    }

    async fn post_tracking_query(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        payload: &serde_json::Value,
    ) -> Result<TrackedIssueResponse, GithubError> {
        let scope = RepoTokenScope::IssuesAndPullRequestsRead;
        let (mut token, origin) =
            self.get_or_mint_repo_scoped_token(installation_id, repository, scope).await?;
        let post = http::Method::POST;
        let mut response =
            self.send_json(post.clone(), "/graphql", token.bearer.as_str(), payload).await;
        if origin == TokenOrigin::Cached
            && matches!(response, Err(GithubError::HttpStatus { status: 401, .. }))
        {
            self.tracking_tokens.lock().await.remove_rejected(&token);
            (token, _) =
                self.get_or_mint_repo_scoped_token(installation_id, repository, scope).await?;
            response = self.send_json(post, "/graphql", token.bearer.as_str(), payload).await;
        }
        if matches!(response, Err(GithubError::HttpStatus { status: 401 | 404, .. })) {
            self.tracking_tokens.lock().await.remove_rejected(&token);
        }
        response
    }

    fn repo_token_cache(&self, scope: RepoTokenScope) -> &tokio::sync::Mutex<RepoTokenCache> {
        match scope {
            RepoTokenScope::ContentsRead => &self.contents_tokens,
            RepoTokenScope::DiscussionsRead => &self.discussion_tokens,
            RepoTokenScope::IssuesRead => &self.issue_tokens,
            RepoTokenScope::IssuesWrite => &self.issue_write_tokens,
            RepoTokenScope::PullRequestsRead => &self.pull_request_tokens,
            RepoTokenScope::IssuesAndPullRequestsRead => &self.tracking_tokens,
        }
    }

    pub async fn open_issue(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<features::insights::OpenedIssue, GithubError> {
        tokio::time::timeout(
            OPERATION_TIMEOUT,
            self.open_issue_inner(owner, repo, hint_installation_id, title, body, labels),
        )
        .await
        .map_err(|_| GithubError::Timeout)?
    }

    async fn open_issue_inner(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<features::insights::OpenedIssue, GithubError> {
        let path = format!("/repos/{}/{}/issues", owner.as_str(), repo.as_str());
        let payload = serde_json::json!({
            "title": title,
            "body": body,
            "labels": labels,
        });
        let (response, _) = self
            .with_installation_refresh(
                owner,
                repo,
                hint_installation_id,
                TokenInvalidation::OnInstallationChange,
                |installation_id| {
                    self.write_issue_with_token::<CreatedIssueResponse>(
                        installation_id,
                        repo,
                        &http::Method::POST,
                        &path,
                        &payload,
                    )
                },
            )
            .await?;
        let issue_i32 = i32::try_from(response.number).map_err(|_| {
            GithubError::InvalidResponse(format!(
                "GitHub issue number {} out of range",
                response.number
            ))
        })?;
        let number = database::types::PositiveInteger::try_from(issue_i32).map_err(|_| {
            GithubError::InvalidResponse(format!(
                "GitHub issue number {} must be positive",
                response.number
            ))
        })?;
        let url_valid = !response.html_url.is_empty()
            && response.html_url.len() <= 2048
            && (response.html_url.starts_with("https://")
                || response.html_url.starts_with("http://"))
            && !response.html_url.bytes().any(|byte| byte <= 0x20 || byte == 0x7f);
        if !url_valid {
            return Err(GithubError::InvalidResponse(
                "GitHub issue html_url must be a valid http(s) URL".to_owned(),
            ));
        }
        Ok(features::insights::OpenedIssue { number, url: response.html_url })
    }

    async fn write_issue_with_token<Resp: serde::de::DeserializeOwned>(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        method: &http::Method,
        path: &str,
        payload: &serde_json::Value,
    ) -> Result<Resp, GithubError> {
        let (mut token, origin) = self
            .get_or_mint_repo_scoped_token(installation_id, repository, RepoTokenScope::IssuesWrite)
            .await?;
        let mut response =
            self.send_json(method.clone(), path, token.bearer.as_str(), payload).await;
        if origin == TokenOrigin::Cached
            && matches!(response, Err(GithubError::HttpStatus { status: 401, .. }))
        {
            self.issue_write_tokens.lock().await.remove_rejected(&token);
            (token, _) = self
                .get_or_mint_repo_scoped_token(
                    installation_id,
                    repository,
                    RepoTokenScope::IssuesWrite,
                )
                .await?;
            response = self.send_json(method.clone(), path, token.bearer.as_str(), payload).await;
        }
        if matches!(response, Err(GithubError::HttpStatus { status: 401 | 404, .. })) {
            self.issue_write_tokens.lock().await.remove_rejected(&token);
        }
        response
    }

    pub async fn answer_issue(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
        answer: features::insights::IssueAnswer<'_>,
    ) -> Result<(), GithubError> {
        let issue = format!("/repos/{}/{}/issues/{}", owner.as_str(), repo.as_str(), *issue_number);
        let (method, path, payload) = match answer {
            features::insights::IssueAnswer::Comment(body) => (
                http::Method::POST,
                format!("{issue}/comments"),
                serde_json::json!({ "body": body }),
            ),
            features::insights::IssueAnswer::Reopen => {
                (http::Method::PATCH, issue, serde_json::json!({ "state": "open" }))
            },
        };
        let written = self.with_installation_refresh(
            owner,
            repo,
            hint_installation_id,
            TokenInvalidation::OnInstallationChange,
            |installation_id| {
                self.write_issue_with_token::<serde::de::IgnoredAny>(
                    installation_id,
                    repo,
                    &method,
                    &path,
                    &payload,
                )
            },
        );
        tokio::time::timeout(OPERATION_TIMEOUT, written)
            .await
            .map_err(|_| GithubError::Timeout)??;
        Ok(())
    }

    pub async fn contains_commit(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        commit: &database::types::Commit,
        version: &database::types::fixes::RunningVersion,
    ) -> Result<bool, GithubError> {
        let path = format!(
            "/repos/{}/{}/compare/{}...{}?per_page=1&page=2",
            owner.as_str(),
            repo.as_str(),
            commit.as_str(),
            version.as_str(),
        );
        let compared = self.with_installation_refresh(
            owner,
            repo,
            hint_installation_id,
            TokenInvalidation::OnInstallationChange,
            |installation_id| self.compare_with_token(installation_id, repo, &path),
        );
        let (response, _) = tokio::time::timeout(OPERATION_TIMEOUT, compared)
            .await
            .map_err(|_| GithubError::Timeout)??;
        match response.status.as_str() {
            "ahead" | "identical" => Ok(true),
            "behind" | "diverged" => Ok(false),
            other => Err(GithubError::InvalidResponse(format!(
                "unexpected GitHub comparison status {other:?}"
            ))),
        }
    }

    async fn compare_with_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        path: &str,
    ) -> Result<CompareResponse, GithubError> {
        let scope = RepoTokenScope::ContentsRead;
        let (mut token, origin) =
            self.get_or_mint_repo_scoped_token(installation_id, repository, scope).await?;
        let mut response = self.send_get(path, token.bearer.as_str()).await;
        if origin == TokenOrigin::Cached
            && matches!(response, Err(GithubError::HttpStatus { status: 401, .. }))
        {
            self.contents_tokens.lock().await.remove_rejected(&token);
            (token, _) =
                self.get_or_mint_repo_scoped_token(installation_id, repository, scope).await?;
            response = self.send_get(path, token.bearer.as_str()).await;
        }
        if matches!(response, Err(GithubError::HttpStatus { status: 401, .. })) {
            self.contents_tokens.lock().await.remove_rejected(&token);
        }
        response
    }

    async fn get_or_mint_repo_scoped_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        scope: RepoTokenScope,
    ) -> Result<(RepoToken, TokenOrigin), GithubError> {
        self.get_or_mint_in_cache(self.repo_token_cache(scope), installation_id, repository, scope)
            .await
    }

    async fn get_or_mint_in_cache(
        &self,
        cache: &tokio::sync::Mutex<RepoTokenCache>,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        scope: RepoTokenScope,
    ) -> Result<(RepoToken, TokenOrigin), GithubError> {
        let key = RepoTokenKey::new(installation_id, repository);
        let slot = cache.lock().await.slot(key.clone(), tokio::time::Instant::now());
        let mut origin = TokenOrigin::Cached;
        let token = slot
            .get_or_try_init(|| async {
                origin = TokenOrigin::Minted;
                self.mint_repo_scoped_token(installation_id, repository, scope)
                    .await
                    .map(std::sync::Arc::new)
            })
            .await?;
        Ok((RepoToken { key, bearer: std::sync::Arc::clone(token) }, origin))
    }

    async fn get_issue_with_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        path: &str,
    ) -> Result<IssueStatusResponse, GithubError> {
        let (mut token, origin) = self
            .get_or_mint_repo_scoped_token(installation_id, repository, RepoTokenScope::IssuesRead)
            .await?;
        let mut response = self.send_get(path, token.bearer.as_str()).await;
        if origin == TokenOrigin::Cached
            && matches!(response, Err(GithubError::HttpStatus { status: 401, .. }))
        {
            self.issue_tokens.lock().await.remove_rejected(&token);
            (token, _) = self
                .get_or_mint_repo_scoped_token(
                    installation_id,
                    repository,
                    RepoTokenScope::IssuesRead,
                )
                .await?;
            response = self.send_get(path, token.bearer.as_str()).await;
        }
        if matches!(response, Err(GithubError::HttpStatus { status: 401 | 404, .. })) {
            self.issue_tokens.lock().await.remove_rejected(&token);
        }
        response
    }

    pub async fn fetch_repo_file(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        file_path: &str,
        git_ref: &str,
        max_bytes: usize,
    ) -> Result<RepoFileFetch, GithubError> {
        assert!(max_bytes > 0);
        assert!(max_bytes <= RESPONSE_BODY_MAX_BYTES);
        tokio::time::timeout(
            OPERATION_TIMEOUT,
            self.fetch_repo_file_inner(
                owner,
                repo,
                hint_installation_id,
                file_path,
                git_ref,
                max_bytes,
            ),
        )
        .await
        .map_err(|_| GithubError::Timeout)?
    }

    async fn fetch_repo_file_inner(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        file_path: &str,
        git_ref: &str,
        max_bytes: usize,
    ) -> Result<RepoFileFetch, GithubError> {
        let path = build_repo_file_path(owner, repo, file_path, git_ref)?;
        let (file, refreshed_installation_id) = self
            .with_installation_refresh(
                owner,
                repo,
                hint_installation_id,
                TokenInvalidation::OnInstallationChange,
                |installation_id| {
                    self.get_repo_file_with_token(installation_id, repo, &path, max_bytes)
                },
            )
            .await?;
        Ok(RepoFileFetch { file, refreshed_installation_id })
    }

    async fn get_repo_file_with_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        path: &str,
        max_bytes: usize,
    ) -> Result<RepoFileLookup, GithubError> {
        assert!(path.starts_with('/'));
        assert!(max_bytes > 0);
        let (mut token, origin) = self
            .get_or_mint_repo_scoped_token(
                installation_id,
                repository,
                RepoTokenScope::ContentsRead,
            )
            .await?;
        let mut response =
            self.send_get_raw(path, token.bearer.as_str(), GITHUB_RAW_ACCEPT, max_bytes).await;
        if origin == TokenOrigin::Cached
            && matches!(response, Err(GithubError::HttpStatus { status: 401, .. }))
        {
            self.contents_tokens.lock().await.remove_rejected(&token);
            (token, _) = self
                .get_or_mint_repo_scoped_token(
                    installation_id,
                    repository,
                    RepoTokenScope::ContentsRead,
                )
                .await?;
            response =
                self.send_get_raw(path, token.bearer.as_str(), GITHUB_RAW_ACCEPT, max_bytes).await;
        }
        match response {
            Ok(bytes) => {
                assert!(bytes.len() <= max_bytes);
                let text = String::from_utf8(bytes.to_vec()).map_err(|_| {
                    GithubError::InvalidResponse("repository file is not valid UTF-8".to_owned())
                })?;
                Ok(RepoFileLookup::Found(text))
            },
            Err(GithubError::HttpStatus { status: 404, .. }) => Ok(RepoFileLookup::NotFound),
            Err(error @ GithubError::HttpStatus { status: 401, .. }) => {
                self.contents_tokens.lock().await.remove_rejected(&token);
                Err(error)
            },
            Err(error) => Err(error),
        }
    }

    pub async fn fetch_pull_request(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        pull_number: database::types::PositiveInteger,
    ) -> Result<PullRequestFetch, GithubError> {
        tokio::time::timeout(
            OPERATION_TIMEOUT,
            self.fetch_pull_request_inner(owner, repo, hint_installation_id, pull_number),
        )
        .await
        .map_err(|_| GithubError::Timeout)?
    }

    async fn fetch_pull_request_inner(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        pull_number: database::types::PositiveInteger,
    ) -> Result<PullRequestFetch, GithubError> {
        let path = format!("/repos/{}/{}/pulls/{}", owner.as_str(), repo.as_str(), *pull_number);
        let (pull_request, refreshed_installation_id) = self
            .with_installation_refresh(
                owner,
                repo,
                hint_installation_id,
                TokenInvalidation::OnInstallationChange,
                |installation_id| self.get_pull_request_with_token(installation_id, repo, &path),
            )
            .await?;
        Ok(PullRequestFetch { pull_request, refreshed_installation_id })
    }

    async fn get_pull_request_with_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        path: &str,
    ) -> Result<PullRequestLookup, GithubError> {
        assert!(path.starts_with('/'));
        let (mut token, origin) = self
            .get_or_mint_repo_scoped_token(
                installation_id,
                repository,
                RepoTokenScope::PullRequestsRead,
            )
            .await?;
        let mut response: Result<PullRequestResponse, GithubError> =
            self.send_get(path, token.bearer.as_str()).await;
        if origin == TokenOrigin::Cached
            && matches!(response, Err(GithubError::HttpStatus { status: 401, .. }))
        {
            self.pull_request_tokens.lock().await.remove_rejected(&token);
            (token, _) = self
                .get_or_mint_repo_scoped_token(
                    installation_id,
                    repository,
                    RepoTokenScope::PullRequestsRead,
                )
                .await?;
            response = self.send_get(path, token.bearer.as_str()).await;
        }
        match response {
            Ok(pr) => Ok(PullRequestLookup::Found(Box::new(parse_pull_request_response(pr)?))),
            Err(GithubError::HttpStatus { status: 404, .. }) => Ok(PullRequestLookup::NotFound),
            Err(error @ GithubError::HttpStatus { status: 401, .. }) => {
                self.pull_request_tokens.lock().await.remove_rejected(&token);
                Err(error)
            },
            Err(error) => Err(error),
        }
    }

    pub async fn list_commit_check_runs(
        &self,
        installation_id: Option<database::types::PositiveBigint>,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        head_sha: &database::types::Commit,
        check_name: &str,
    ) -> Result<CommitCheckRuns, GithubError> {
        assert_ne!(check_name, "");
        let encoded_name = encode_uri_component(check_name);
        let path = format!(
            "/repos/{}/{}/commits/{}/check-runs?\
             check_name={encoded_name}&app_id={}&filter=all&per_page={COMMIT_CHECK_RUNS_PER_PAGE}",
            owner.as_str(),
            repo.as_str(),
            head_sha.as_str(),
            *self.app_id,
        );
        if path.len() > URL_MAX_LEN {
            return Err(GithubError::InvalidResponse(format!(
                "commit check runs path exceeded {URL_MAX_LEN} bytes"
            )));
        }
        let (response, refreshed_installation_id): (
            CommitCheckRunsResponse,
            Option<database::types::PositiveBigint>,
        ) = self.send_get_with_installation_token(owner, repo, installation_id, &path).await?;
        if response.check_runs.len() > COMMIT_CHECK_RUNS_PER_PAGE {
            return Err(GithubError::InvalidResponse(format!(
                "{} commit check runs exceeded page size {COMMIT_CHECK_RUNS_PER_PAGE}",
                response.check_runs.len()
            )));
        }
        let mut check_runs = Vec::with_capacity(response.check_runs.len());
        for item in response.check_runs {
            if item.app.is_some_and(|app| app.id != *self.app_id) {
                continue;
            }
            let id = database::types::PositiveBigint::try_from(item.id).map_err(|_| {
                GithubError::InvalidResponse(format!("check run id {} is not positive", item.id))
            })?;
            check_runs.push(ListedCheckRun { id, external_id: item.external_id });
        }
        assert!(check_runs.len() <= COMMIT_CHECK_RUNS_PER_PAGE);
        Ok(CommitCheckRuns { check_runs, refreshed_installation_id })
    }

    pub async fn create_check_run(
        &self,
        installation_id: Option<database::types::PositiveBigint>,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        payload: &CreateCheckRunRequest,
    ) -> Result<CreatedCheckRun, GithubError> {
        let path = format!("/repos/{}/{}/check-runs", owner.as_str(), repo.as_str());
        let (response, refreshed_installation_id): (
            CheckRunResponse,
            Option<database::types::PositiveBigint>,
        ) = self
            .send_with_installation_token(
                owner,
                repo,
                installation_id,
                http::Method::POST,
                &path,
                payload,
            )
            .await?;
        let check_run_id =
            database::types::PositiveBigint::try_from(response.id).map_err(|_| {
                GithubError::InvalidResponse(format!(
                    "check run id {} is not positive",
                    response.id
                ))
            })?;
        Ok(CreatedCheckRun { check_run_id, refreshed_installation_id })
    }

    pub async fn update_check_run(
        &self,
        installation_id: Option<database::types::PositiveBigint>,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        check_run_id: database::types::PositiveBigint,
        payload: &UpdateCheckRunRequest,
    ) -> Result<Option<database::types::PositiveBigint>, GithubError> {
        let path =
            format!("/repos/{}/{}/check-runs/{}", owner.as_str(), repo.as_str(), *check_run_id);
        let (updated, refreshed_installation_id): (
            CheckRunResponse,
            Option<database::types::PositiveBigint>,
        ) = self
            .send_with_installation_token(
                owner,
                repo,
                installation_id,
                http::Method::PATCH,
                &path,
                payload,
            )
            .await?;
        if updated.id != *check_run_id {
            return Err(GithubError::InvalidResponse(format!(
                "updated check run id {} did not match {}",
                updated.id, *check_run_id
            )));
        }
        Ok(refreshed_installation_id)
    }

    async fn send_get_with_installation_token<Resp>(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        path: &str,
    ) -> Result<(Resp, Option<database::types::PositiveBigint>), GithubError>
    where
        Resp: serde::de::DeserializeOwned,
    {
        assert!(path.starts_with('/'));
        assert!(path.len() <= URL_MAX_LEN);
        tokio::time::timeout(
            OPERATION_TIMEOUT,
            self.with_installation_refresh(
                owner,
                repo,
                hint_installation_id,
                TokenInvalidation::BeforeInstallationLookup,
                |installation_id| {
                    self.send_with_scoped_token(
                        installation_id,
                        InstallationTokenScope::ChecksWrite,
                        http::Method::GET,
                        path,
                        None,
                    )
                },
            ),
        )
        .await
        .map_err(|_| GithubError::Timeout)?
    }

    async fn send_with_installation_token<Req, Resp>(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        method: http::Method,
        path: &str,
        payload: &Req,
    ) -> Result<(Resp, Option<database::types::PositiveBigint>), GithubError>
    where
        Req: serde::Serialize,
        Resp: serde::de::DeserializeOwned,
    {
        tokio::time::timeout(
            OPERATION_TIMEOUT,
            self.send_with_installation_token_inner(
                owner,
                repo,
                hint_installation_id,
                method,
                path,
                payload,
            ),
        )
        .await
        .map_err(|_| GithubError::Timeout)?
    }

    async fn send_with_installation_token_inner<Req, Resp>(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        method: http::Method,
        path: &str,
        payload: &Req,
    ) -> Result<(Resp, Option<database::types::PositiveBigint>), GithubError>
    where
        Req: serde::Serialize,
        Resp: serde::de::DeserializeOwned,
    {
        let encoded = encode_json_body(payload)?;
        self.with_installation_refresh(
            owner,
            repo,
            hint_installation_id,
            TokenInvalidation::BeforeInstallationLookup,
            |installation_id| {
                self.send_with_scoped_token(
                    installation_id,
                    InstallationTokenScope::ChecksWrite,
                    method.clone(),
                    path,
                    Some(encoded.clone()),
                )
            },
        )
        .await
    }

    fn token_cache(
        &self,
        scope: InstallationTokenScope,
    ) -> &tokio::sync::Mutex<std::collections::BTreeMap<i64, CachedToken>> {
        match scope {
            InstallationTokenScope::ChecksWrite => &self.check_tokens,
            InstallationTokenScope::MetadataRead => &self.metadata_tokens,
        }
    }

    async fn evict_token_for_scope(
        &self,
        installation_id: database::types::PositiveBigint,
        scope: InstallationTokenScope,
    ) {
        let mut guard = self.token_cache(scope).lock().await;
        assert!(guard.len() <= TOKEN_CACHE_ENTRIES_MAX);
        drop(guard.remove(&*installation_id));
        assert!(guard.len() <= TOKEN_CACHE_ENTRIES_MAX);
    }

    async fn evict_all_cached_tokens(&self, installation_id: database::types::PositiveBigint) {
        self.evict_token_for_scope(installation_id, InstallationTokenScope::ChecksWrite).await;
        self.evict_token_for_scope(installation_id, InstallationTokenScope::MetadataRead).await;
        self.issue_tokens
            .lock()
            .await
            .entries
            .retain(|key, _| key.installation_id != installation_id);
        self.issue_write_tokens
            .lock()
            .await
            .entries
            .retain(|key, _| key.installation_id != installation_id);
        self.contents_tokens
            .lock()
            .await
            .entries
            .retain(|key, _| key.installation_id != installation_id);
        self.clone_tokens
            .lock()
            .await
            .entries
            .retain(|key, _| key.installation_id != installation_id);
        self.pull_request_tokens
            .lock()
            .await
            .entries
            .retain(|key, _| key.installation_id != installation_id);
        self.discussion_tokens
            .lock()
            .await
            .entries
            .retain(|key, _| key.installation_id != installation_id);
        self.tracking_tokens
            .lock()
            .await
            .entries
            .retain(|key, _| key.installation_id != installation_id);
    }

    async fn send_with_scoped_token<Resp>(
        &self,
        installation_id: database::types::PositiveBigint,
        scope: InstallationTokenScope,
        method: http::Method,
        path: &str,
        json_body: Option<bytes::Bytes>,
    ) -> Result<Resp, GithubError>
    where
        Resp: serde::de::DeserializeOwned,
    {
        assert!(path.starts_with('/'));
        let (token, origin) = self.get_or_mint_installation_token(installation_id, scope).await?;
        match self.send_request(method.clone(), path, token.as_str(), json_body.clone()).await {
            Ok(response) => Ok(response),
            Err(GithubError::HttpStatus { status: 401, .. }) if origin == TokenOrigin::Cached => {
                self.evict_token_for_scope(installation_id, scope).await;
                let (fresh, _) =
                    self.get_or_mint_installation_token(installation_id, scope).await?;
                self.send_request(method, path, fresh.as_str(), json_body).await
            },
            Err(error) => Err(error),
        }
    }

    async fn get_or_mint_installation_token(
        &self,
        installation_id: database::types::PositiveBigint,
        scope: InstallationTokenScope,
    ) -> Result<(zeroize::Zeroizing<String>, TokenOrigin), GithubError> {
        let now = tokio::time::Instant::now();
        let cache = self.token_cache(scope);
        {
            let guard = cache.lock().await;
            assert!(guard.len() <= TOKEN_CACHE_ENTRIES_MAX);
            if let Some(entry) = guard.get(&*installation_id)
                && entry.expires_at > now
            {
                return Ok((entry.token.clone(), TokenOrigin::Cached));
            }
        }
        let jwt = self.get_or_sign_jwt().await?;
        let path = format!("/app/installations/{}/access_tokens", *installation_id);
        let (permission, access) = scope.permission();
        assert_ne!(permission, "");
        assert_ne!(access, "");
        let body = serde_json::json!({
            "permissions": {
                permission: access
            }
        });
        let response: AccessTokenResponse =
            self.send_json(http::Method::POST, &path, jwt.as_str(), &body).await?;
        let token = parse_access_token(response.token)?;
        let mut guard = cache.lock().await;
        guard.retain(|_, entry| entry.expires_at > now);
        if !guard.contains_key(&*installation_id) && guard.len() == TOKEN_CACHE_ENTRIES_MAX {
            let oldest_key = guard.iter().min_by_key(|(_, entry)| entry.expires_at).map_or_else(
                || unreachable!("non-empty bounded token cache always has an oldest entry"),
                |(&entry_key, _)| entry_key,
            );
            let removed = guard.remove(&oldest_key);
            assert!(removed.is_some());
        }
        guard.insert(
            *installation_id,
            CachedToken { token: token.clone(), expires_at: now + TOKEN_CACHE_TTL },
        );
        assert!(guard.len() <= TOKEN_CACHE_ENTRIES_MAX);
        Ok((token, TokenOrigin::Minted))
    }

    async fn send_get_raw(
        &self,
        path: &str,
        bearer: &str,
        accept: &'static str,
        max_bytes: usize,
    ) -> Result<bytes::Bytes, GithubError> {
        assert!(path.starts_with('/'));
        assert!(max_bytes > 0);
        assert!(max_bytes <= RESPONSE_BODY_MAX_BYTES);
        let auth_header = zeroize::Zeroizing::new(format!("Bearer {bearer}"));
        let mut authorization = http::HeaderValue::from_str(auth_header.as_str())
            .map_err(|error| GithubError::Transport(format!("invalid bearer token: {error}")))?;
        authorization.set_sensitive(true);
        drop(auth_header);
        let extra_headers = [(
            http::HeaderName::from_static("x-github-api-version"),
            http::HeaderValue::from_static(GITHUB_API_VERSION),
        )];

        let (status, body) = self
            .transport
            .send(TransportRequest {
                method: http::Method::GET,
                path_and_query: path,
                auth_header: Some((http::header::AUTHORIZATION, authorization)),
                accept,
                user_agent: USER_AGENT,
                extra_headers: &extra_headers,
                json_body: None,
            })
            .await?;

        if status != http::StatusCode::OK {
            let snippet = truncate_snippet(&body, ERROR_BODY_SNIPPET_MAX_BYTES);
            return Err(GithubError::HttpStatus { status: status.as_u16(), body: snippet });
        }

        if body.len() > max_bytes {
            return Err(GithubError::ResponseTooLarge { bytes: Some(body.len()), max_bytes });
        }

        assert!(body.len() <= max_bytes);
        Ok(body)
    }

    async fn send_get<Resp>(&self, path: &str, bearer: &str) -> Result<Resp, GithubError>
    where
        Resp: serde::de::DeserializeOwned,
    {
        self.send_request(http::Method::GET, path, bearer, None).await
    }

    async fn send_json<Req, Resp>(
        &self,
        method: http::Method,
        path: &str,
        bearer: &str,
        payload: &Req,
    ) -> Result<Resp, GithubError>
    where
        Req: serde::Serialize,
        Resp: serde::de::DeserializeOwned,
    {
        let encoded = encode_json_body(payload)?;
        self.send_request(method, path, bearer, Some(encoded)).await
    }

    async fn send_request<Resp>(
        &self,
        method: http::Method,
        path: &str,
        bearer: &str,
        json_body: Option<bytes::Bytes>,
    ) -> Result<Resp, GithubError>
    where
        Resp: serde::de::DeserializeOwned,
    {
        let (_, decoded) =
            self.send_request_over(&self.transport, method, path, bearer, json_body).await?;
        Ok(decoded)
    }

    async fn send_request_over<Resp>(
        &self,
        transport: &HttpTransport,
        method: http::Method,
        path: &str,
        bearer: &str,
        json_body: Option<bytes::Bytes>,
    ) -> Result<(http::HeaderMap, Resp), GithubError>
    where
        Resp: serde::de::DeserializeOwned,
    {
        let auth_header = zeroize::Zeroizing::new(format!("Bearer {bearer}"));
        let mut authorization = http::HeaderValue::from_str(auth_header.as_str())
            .map_err(|error| GithubError::Transport(format!("invalid bearer token: {error}")))?;
        authorization.set_sensitive(true);
        drop(auth_header);
        let extra_headers = [(
            http::HeaderName::from_static("x-github-api-version"),
            http::HeaderValue::from_static(GITHUB_API_VERSION),
        )];

        let TransportResponse { status, headers, body } = transport
            .send_for_response(TransportRequest {
                method,
                path_and_query: path,
                auth_header: Some((http::header::AUTHORIZATION, authorization)),
                accept: GITHUB_ACCEPT,
                user_agent: USER_AGENT,
                extra_headers: &extra_headers,
                json_body,
            })
            .await?;

        if !status.is_success() {
            let snippet = truncate_snippet(&body, ERROR_BODY_SNIPPET_MAX_BYTES);
            return Err(GithubError::HttpStatus { status: status.as_u16(), body: snippet });
        }

        let decoded = serde_json::from_slice(&body).map_err(|error| {
            GithubError::InvalidResponse(format!("JSON decode failed: {error}"))
        })?;
        Ok((headers, decoded))
    }

    pub async fn list_hook_deliveries(
        &self,
        cursor: Option<&str>,
    ) -> Result<features::webhook_recovery::HookDeliveryPage, GithubError> {
        let per_page = features::webhook_recovery::DELIVERIES_PER_PAGE;
        let mut path = format!("/app/hook/deliveries?per_page={per_page}");
        if let Some(cursor) = cursor {
            path.push_str("&cursor=");
            path.push_str(cursor);
        }
        let jwt = self.get_or_sign_jwt().await?;
        let (headers, found): (_, Vec<HookDeliveryResponse>) = self
            .send_request_over(&self.transport, http::Method::GET, &path, jwt.as_str(), None)
            .await?;
        if found.len() > usize::from(per_page) {
            return Err(GithubError::InvalidResponse(format!(
                "{} deliveries in a page of {per_page}",
                found.len()
            )));
        }
        let deliveries =
            found.into_iter().map(parse_hook_delivery).collect::<Result<Vec<_>, _>>()?;
        Ok(features::webhook_recovery::HookDeliveryPage {
            deliveries,
            next_cursor: next_cursor(&headers)?,
        })
    }

    pub async fn fetch_hook_payload(&self, id: u64) -> Result<Vec<u8>, GithubError> {
        let jwt = self.get_or_sign_jwt().await?;
        let transport = self.transport.clone().with_response_body_max(HOOK_DELIVERY_BODY_MAX_BYTES);
        let path = format!("/app/hook/deliveries/{id}");
        let (_, detail): (_, HookDeliveryDetailResponse) = self
            .send_request_over(&transport, http::Method::GET, &path, jwt.as_str(), None)
            .await?;
        if detail.id != id {
            return Err(GithubError::InvalidResponse(format!(
                "asked for delivery {id} and got {}",
                detail.id
            )));
        }
        let payload = detail
            .request
            .payload
            .ok_or_else(|| GithubError::InvalidResponse(format!("delivery {id} has no payload")))?;
        serde_json::to_vec(&payload)
            .map_err(|error| GithubError::InvalidResponse(format!("delivery {id}: {error}")))
    }

    pub async fn list_pull_requests_page(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        page: std::num::NonZeroU16,
    ) -> Result<features::pull_request_sync::PullRequestPage, GithubError> {
        tokio::time::timeout(
            PULL_REQUESTS_OPERATION_TIMEOUT,
            self.list_pull_requests_page_inner(owner, repo, hint_installation_id, page),
        )
        .await
        .map_err(|_| GithubError::Timeout)?
    }

    async fn list_pull_requests_page_inner(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        page: std::num::NonZeroU16,
    ) -> Result<features::pull_request_sync::PullRequestPage, GithubError> {
        let per_page = features::pull_request_sync::PULL_REQUESTS_PER_PAGE;
        let path = format!(
            "/repos/{}/{}/pulls?state=all&sort=updated&direction=desc&per_page={per_page}&\
             page={}",
            owner.as_str(),
            repo.as_str(),
            page.get(),
        );
        assert!(path.starts_with('/'));
        assert!(path.len() <= URL_MAX_LEN);
        let ((pull_requests, has_next), refreshed_installation_id) = self
            .with_installation_refresh(
                owner,
                repo,
                hint_installation_id,
                TokenInvalidation::OnInstallationChange,
                |installation_id| {
                    self.get_pull_requests_page_with_token(installation_id, repo, &path, per_page)
                },
            )
            .await?;
        Ok(features::pull_request_sync::PullRequestPage {
            pull_requests,
            has_next,
            refreshed_installation_id,
        })
    }

    async fn get_pull_requests_page_with_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        path: &str,
        per_page: u8,
    ) -> Result<(Vec<database::queries::pull_requests::PullRequestRecord>, bool), GithubError> {
        assert!(path.starts_with('/'));
        assert!(per_page > 0);
        let transport = self
            .transport
            .clone()
            .with_timeout(PULL_REQUESTS_REQUEST_TIMEOUT)
            .with_response_body_max(PULL_REQUESTS_PAGE_BODY_MAX_BYTES);
        let (mut token, origin) = self
            .get_or_mint_repo_scoped_token(
                installation_id,
                repository,
                RepoTokenScope::PullRequestsRead,
            )
            .await?;
        let mut response: Result<(http::HeaderMap, Vec<PullRequestSummaryResponse>), GithubError> =
            self.send_request_over(&transport, http::Method::GET, path, token.bearer.as_str(), None)
                .await;
        if origin == TokenOrigin::Cached
            && matches!(response, Err(GithubError::HttpStatus { status: 401, .. }))
        {
            self.pull_request_tokens.lock().await.remove_rejected(&token);
            (token, _) = self
                .get_or_mint_repo_scoped_token(
                    installation_id,
                    repository,
                    RepoTokenScope::PullRequestsRead,
                )
                .await?;
            response = self
                .send_request_over(&transport, http::Method::GET, path, token.bearer.as_str(), None)
                .await;
        }
        if matches!(response, Err(GithubError::HttpStatus { status: 401 | 404, .. })) {
            self.pull_request_tokens.lock().await.remove_rejected(&token);
        }
        let (headers, found) = response?;
        if found.len() > usize::from(per_page) {
            return Err(GithubError::InvalidResponse(format!(
                "{} pull requests in a page of {per_page}",
                found.len()
            )));
        }
        let pull_requests =
            found.iter().map(parse_pull_request_summary).collect::<Result<Vec<_>, _>>()?;
        assert!(pull_requests.len() <= usize::from(per_page));
        let has_next = match has_next_link(&headers)? {
            Some(has_next) => has_next,
            None => pull_requests.len() == usize::from(per_page),
        };
        Ok((pull_requests, has_next))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RepoRead<'a> {
    pub scope: RepoTokenScope,
    pub path: &'a str,
    pub graphql: Option<&'a serde_json::Value>,
}

impl Client {
    pub async fn read_repository(
        &self,
        owner: &database::types::GithubLogin,
        repo: &database::types::GithubRepoName,
        hint_installation_id: Option<database::types::PositiveBigint>,
        read: RepoRead<'_>,
    ) -> Result<serde_json::Value, GithubError> {
        assert!(read.scope.permissions().iter().all(|(_, access)| *access == "read"));
        assert!(read.path.starts_with('/'));
        assert!(read.path.len() <= URL_MAX_LEN);
        let reading = self.with_installation_refresh(
            owner,
            repo,
            hint_installation_id,
            TokenInvalidation::OnInstallationChange,
            |installation_id| self.read_with_token(installation_id, repo, read),
        );
        let (body, _) = tokio::time::timeout(PULL_REQUESTS_OPERATION_TIMEOUT, reading)
            .await
            .map_err(|_| GithubError::Timeout)??;
        Ok(body)
    }

    async fn read_with_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &database::types::GithubRepoName,
        read: RepoRead<'_>,
    ) -> Result<serde_json::Value, GithubError> {
        let transport = self
            .transport
            .clone()
            .with_timeout(PULL_REQUESTS_REQUEST_TIMEOUT)
            .with_response_body_max(PULL_REQUESTS_PAGE_BODY_MAX_BYTES);
        let (mut token, origin) =
            self.get_or_mint_repo_scoped_token(installation_id, repository, read.scope).await?;
        let mut response = self.send_read(&transport, read, token.bearer.as_str()).await;
        if origin == TokenOrigin::Cached
            && matches!(response, Err(GithubError::HttpStatus { status: 401, .. }))
        {
            self.repo_token_cache(read.scope).lock().await.remove_rejected(&token);
            (token, _) =
                self.get_or_mint_repo_scoped_token(installation_id, repository, read.scope).await?;
            response = self.send_read(&transport, read, token.bearer.as_str()).await;
        }
        if matches!(response, Err(GithubError::HttpStatus { status: 401 | 404, .. })) {
            self.repo_token_cache(read.scope).lock().await.remove_rejected(&token);
        }
        response
    }

    async fn send_read(
        &self,
        transport: &HttpTransport,
        read: RepoRead<'_>,
        bearer: &str,
    ) -> Result<serde_json::Value, GithubError> {
        let (method, body) = match read.graphql {
            Some(query) => (http::Method::POST, Some(encode_json_body(query)?)),
            None => (http::Method::GET, None),
        };
        let (_, answer) =
            self.send_request_over(transport, method, read.path, bearer, body).await?;
        Ok(answer)
    }
}

fn parse_pull_request_summary(
    raw: &PullRequestSummaryResponse,
) -> Result<database::queries::pull_requests::PullRequestRecord, GithubError> {
    let number = database::types::PositiveBigint::try_from(raw.number).map_err(|_| {
        GithubError::InvalidResponse(format!("pull request number {} is not positive", raw.number))
    })?;
    let merged = match raw.merged_at.as_deref() {
        None => false,
        Some(value) => {
            time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
                .map_err(|error| {
                    GithubError::InvalidResponse(format!(
                        "pull request {} has invalid merged_at '{value}': {error}",
                        *number
                    ))
                })?;
            true
        },
    };
    let state = match (raw.state.as_str(), merged) {
        ("open", false) => database::types::PullRequestState::Open,
        ("closed", true) => database::types::PullRequestState::Merged,
        ("closed", false) => database::types::PullRequestState::Closed,
        ("open", true) => {
            return Err(GithubError::InvalidResponse(format!(
                "pull request {} is open with merged_at set",
                *number
            )));
        },
        (other, _) => {
            return Err(GithubError::InvalidResponse(format!(
                "pull request {} has unexpected state '{other}'",
                *number
            )));
        },
    };
    let author = match &raw.user {
        PullRequestUserField::User(user) => {
            database::types::PullRequestAuthor::try_from(user.login.as_str()).map_err(|error| {
                GithubError::InvalidResponse(format!(
                    "pull request {} has invalid author '{}': {error}",
                    *number, user.login
                ))
            })?
        },
        PullRequestUserField::Null => database::types::PullRequestAuthor::ghost(),
        PullRequestUserField::Missing => {
            return Err(GithubError::InvalidResponse(format!(
                "pull request {} is missing user field",
                *number
            )));
        },
    };
    let github_updated_at = time::OffsetDateTime::parse(
        &raw.updated_at,
        &time::format_description::well_known::Rfc3339,
    )
    .map_err(|error| {
        GithubError::InvalidResponse(format!(
            "pull request {} has invalid updated_at '{}': {error}",
            *number, raw.updated_at
        ))
    })?;
    Ok(database::queries::pull_requests::PullRequestRecord {
        number,
        author,
        state,
        github_updated_at,
    })
}

fn has_next_link(headers: &http::HeaderMap) -> Result<Option<bool>, GithubError> {
    let mut saw_link = false;
    for value in headers.get_all(http::header::LINK) {
        saw_link = true;
        let text = value.to_str().map_err(|error| {
            GithubError::InvalidResponse(format!("Link header is not ASCII: {error}"))
        })?;
        let has_next = text
            .split(',')
            .filter_map(|link| link.split_once(';'))
            .any(|(_, parameters)| parameters.split(';').any(|one| one.trim() == "rel=\"next\""));
        if has_next {
            return Ok(Some(true));
        }
    }
    Ok(saw_link.then_some(false))
}

fn parse_hook_delivery(
    raw: HookDeliveryResponse,
) -> Result<features::webhook_recovery::HookDelivery, GithubError> {
    let invalid = |field: &str, error: &dyn std::fmt::Display| {
        GithubError::InvalidResponse(format!("delivery {} {field}: {error}", raw.id))
    };
    let guid = database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(raw.guid)
        .map_err(|error| invalid("guid", &error))?;
    let event = database::queries::github_webhook_deliveries::WebhookEventName::parse(raw.event)
        .map_err(|error| invalid("event", &error))?;
    let delivered_at = time::OffsetDateTime::parse(
        &raw.delivered_at,
        &time::format_description::well_known::Rfc3339,
    )
    .map_err(|error| invalid("delivered_at", &error))?;
    Ok(features::webhook_recovery::HookDelivery {
        id: raw.id,
        guid,
        event,
        action: raw.action,
        repository_id: raw.repository_id,
        delivered_at,
        status_code: raw.status_code.filter(|code| *code != 0),
    })
}

fn next_cursor(headers: &http::HeaderMap) -> Result<Option<String>, GithubError> {
    for value in headers.get_all(http::header::LINK) {
        let text = value.to_str().map_err(|error| {
            GithubError::InvalidResponse(format!("Link header is not ASCII: {error}"))
        })?;
        let Some((target, _)) = text
            .split(',')
            .filter_map(|link| link.split_once(';'))
            .find(|(_, parameters)| parameters.split(';').any(|one| one.trim() == "rel=\"next\""))
        else {
            continue;
        };
        let cursor = target
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>')
            .split_once('?')
            .and_then(|(_, query)| query.split('&').find_map(|pair| pair.strip_prefix("cursor=")))
            .filter(|cursor| is_url_safe_cursor(cursor))
            .ok_or_else(|| {
                GithubError::InvalidResponse("next page Link has no usable cursor".to_owned())
            })?;
        return Ok(Some(cursor.to_owned()));
    }
    Ok(None)
}

fn is_url_safe_cursor(cursor: &str) -> bool {
    let safe = |byte: u8| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'%' | b'=')
    };
    !cursor.is_empty() && cursor.len() <= HOOK_CURSOR_MAX_LEN && cursor.bytes().all(safe)
}

fn encode_uri_component(raw: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    assert!(encoded.len() >= raw.len());
    assert!(encoded.len() <= raw.len() * 3);
    encoded
}

fn build_repo_file_path(
    owner: &database::types::GithubLogin,
    repo: &database::types::GithubRepoName,
    file_path: &str,
    git_ref: &str,
) -> Result<String, GithubError> {
    if file_path.is_empty()
        || file_path.len() > REPO_FILE_PATH_MAX_LEN
        || file_path.starts_with('/')
        || file_path.ends_with('/')
        || file_path.chars().any(char::is_control)
    {
        return Err(GithubError::InvalidResponse(format!(
            "invalid repository file path '{file_path}'"
        )));
    }
    let mut encoded_segments = Vec::new();
    for segment in file_path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(GithubError::InvalidResponse(format!(
                "invalid repository file path '{file_path}'"
            )));
        }
        encoded_segments.push(encode_uri_component(segment));
    }
    if git_ref.is_empty()
        || git_ref.len() > REPO_FILE_REF_MAX_LEN
        || git_ref.chars().any(char::is_control)
    {
        return Err(GithubError::InvalidResponse(format!("invalid git ref '{git_ref}'")));
    }
    let encoded_path = encoded_segments.join("/");
    let encoded_ref = encode_uri_component(git_ref);
    let full = format!(
        "/repos/{}/{}/contents/{encoded_path}?ref={encoded_ref}",
        owner.as_str(),
        repo.as_str()
    );
    assert!(full.starts_with('/'));
    assert!(full.len() <= URL_MAX_LEN);
    Ok(full)
}

fn parse_accessible_repo(
    item: RepoResponse,
    installation_id: database::types::PositiveBigint,
) -> Result<features::github::AccessibleRepo, GithubError> {
    let github_repo_id = database::types::PositiveBigint::try_from(item.id).map_err(|_| {
        GithubError::InvalidResponse(format!("repository id {} is not positive", item.id))
    })?;
    let github_owner = database::types::GithubLogin::try_from(item.owner.login).map_err(|err| {
        GithubError::InvalidResponse(format!("repository owner login invalid: {err}"))
    })?;
    let github_repo = database::types::GithubRepoName::try_from(item.name)
        .map_err(|err| GithubError::InvalidResponse(format!("repository name invalid: {err}")))?;
    let visibility = if item.private {
        database::types::ProjectVisibility::Private
    } else {
        database::types::ProjectVisibility::Public
    };
    let branch_text = item
        .default_branch
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "main".to_owned());
    let default_branch = database::types::NonEmptyText::try_from(branch_text).map_err(|err| {
        GithubError::InvalidResponse(format!("repository default_branch invalid: {err}"))
    })?;
    Ok(features::github::AccessibleRepo {
        github_owner,
        github_repo,
        github_repo_id,
        installation_id,
        visibility,
        default_branch,
        archived: item.archived,
    })
}

fn parse_access_token(raw: String) -> Result<zeroize::Zeroizing<String>, GithubError> {
    let token = zeroize::Zeroizing::new(raw);
    if token.is_empty() {
        return Err(GithubError::InvalidResponse(
            "installation access token response had empty token".to_owned(),
        ));
    }
    if token.len() > ACCESS_TOKEN_BYTES_MAX {
        return Err(GithubError::InvalidResponse(format!(
            "installation access token exceeded {ACCESS_TOKEN_BYTES_MAX} bytes"
        )));
    }
    if !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(GithubError::InvalidResponse(
            "installation access token contained non-ASCII or control bytes".to_owned(),
        ));
    }
    Ok(token)
}

impl features::github::CloneTokenMinter for Client {
    fn mint_clone_token<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repository: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::github::MintedCloneToken,
                        features::github::CloneTokenError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            self.mint_clone_token_for_repo(owner, repository, installation_id).await.map_err(
                |error| match error {
                    GithubError::AppNotInstalled { owner, repo } => {
                        features::github::CloneTokenError::AppNotInstalled { owner, repo }
                    },
                    other => features::github::CloneTokenError::new(other.to_string()),
                },
            )
        })
    }
}

impl features::insights::IssueStatusFetcher for Client {
    fn fetch_issue_state<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::insights::IssueState,
                        features::insights::IssueFetchError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            self.fetch_issue_state(owner, repo, installation_id, issue_number)
                .await
                .map_err(|error| features::insights::IssueFetchError::new(error.to_string()))
        })
    }
}

impl features::fixes::tracking::IssueTracker for Client {
    fn track_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> features::fixes::tracking::Tracking<'a> {
        Box::pin(async move {
            self.track_issue(owner, repo, installation_id, issue_number)
                .await
                .map_err(|error| features::insights::IssueFetchError::new(error.to_string()))
        })
    }
}

impl features::insights::IssueOpener for Client {
    fn details_base_url(&self) -> Option<&str> {
        Some(self.details_base_url.as_str())
    }

    fn open_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        title: &'a str,
        body: &'a str,
        labels: &'a [String],
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::insights::OpenedIssue,
                        features::insights::IssueOpenError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            self.open_issue(owner, repo, installation_id, title, body, labels)
                .await
                .map_err(|error| issue_open_error(&error))
        })
    }

    fn answer_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
        answer: features::insights::IssueAnswer<'a>,
    ) -> features::insights::Answering<'a> {
        Box::pin(async move {
            self.answer_issue(owner, repo, installation_id, issue_number, answer)
                .await
                .map_err(|error| issue_open_error(&error))
        })
    }
}

impl features::fixes::Releases for Client {
    fn contains_commit<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        commit: &'a database::types::Commit,
        version: &'a database::types::fixes::RunningVersion,
    ) -> features::fixes::Comparing<'a> {
        Box::pin(async move {
            match self.contains_commit(owner, repo, installation_id, commit, version).await {
                Ok(true) => Ok(features::fixes::Holds::Yes),
                Ok(false) => Ok(features::fixes::Holds::No),
                Err(GithubError::HttpStatus { status: 404 | 422, .. }) => {
                    Ok(features::fixes::Holds::UnknownVersion)
                },
                Err(error) => {
                    Err(features::insights::IssueFetchError::new(error.operator_summary()))
                },
            }
        })
    }
}

fn issue_open_error(error: &GithubError) -> features::insights::IssueOpenError {
    let message = error.operator_summary();
    match error {
        GithubError::Jwt(_)
        | GithubError::TlsConfig(_)
        | GithubError::AppNotInstalled { .. }
        | GithubError::HttpStatus { status: 400..=499, .. } => {
            features::insights::IssueOpenError::Refused(message)
        },
        GithubError::Transport(_)
        | GithubError::Timeout
        | GithubError::HttpStatus { .. }
        | GithubError::InvalidResponse(_)
        | GithubError::ResponseTooLarge { .. } => {
            features::insights::IssueOpenError::Unconfirmed(message)
        },
    }
}

fn hook_delivery_error(error: &GithubError) -> features::webhook_recovery::HookDeliveryError {
    let message = error.to_string();
    match error {
        GithubError::InvalidResponse(_)
        | GithubError::ResponseTooLarge { .. }
        | GithubError::HttpStatus { status: 404 | 410, .. } => {
            features::webhook_recovery::HookDeliveryError::Unusable(message)
        },
        GithubError::Jwt(_)
        | GithubError::TlsConfig(_)
        | GithubError::Transport(_)
        | GithubError::Timeout
        | GithubError::HttpStatus { .. }
        | GithubError::AppNotInstalled { .. } => {
            features::webhook_recovery::HookDeliveryError::Unavailable(message)
        },
    }
}

impl features::webhook_recovery::HookDeliveries for Client {
    fn list_hook_deliveries<'a>(
        &'a self,
        cursor: Option<&'a str>,
    ) -> features::webhook_recovery::HookAnswer<'a, features::webhook_recovery::HookDeliveryPage>
    {
        Box::pin(async move {
            self.list_hook_deliveries(cursor).await.map_err(|error| hook_delivery_error(&error))
        })
    }

    fn fetch_hook_payload(&self, id: u64) -> features::webhook_recovery::HookAnswer<'_, Vec<u8>> {
        Box::pin(async move {
            self.fetch_hook_payload(id).await.map_err(|error| hook_delivery_error(&error))
        })
    }
}

impl features::pull_request_sync::PullRequestLister for Client {
    fn list_pull_requests_page<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        page: std::num::NonZeroU16,
    ) -> features::pull_request_sync::PullRequestPageFuture<'a> {
        Box::pin(async move {
            self.list_pull_requests_page(owner, repo, installation_id, page).await.map_err(
                |error| match error {
                    GithubError::AppNotInstalled { owner, repo } => {
                        features::pull_request_sync::PullRequestListError::AppNotInstalled {
                            owner,
                            repo,
                        }
                    },
                    other => features::pull_request_sync::PullRequestListError::Unavailable(
                        other.to_string(),
                    ),
                },
            )
        })
    }
}

impl features::github::AccessibleRepoLister for Client {
    fn list_accessible_repos<'a>(
        &'a self,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        Vec<features::github::AccessibleRepo>,
                        features::github::AccessibleReposError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            self.list_accessible_repos().await.map_err(|error| {
                tracing::warn!(%error, "failed to list repositories visible to GitHub App");
                features::github::AccessibleReposError::new(error.operator_summary())
            })
        })
    }
}

impl features::github::RepoFileFetcher for Client {
    fn fetch_repo_file<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repository: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        file_path: &'a str,
        git_ref: &'a str,
        max_bytes: usize,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::github::RepoFileOutcome,
                        features::github::RepoFileError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let fetched = self
                .fetch_repo_file(owner, repository, installation_id, file_path, git_ref, max_bytes)
                .await
                .map_err(|error| {
                    tracing::warn!(%error, file_path, git_ref, "failed to fetch repository file");
                    features::github::RepoFileError::new(error.operator_summary())
                })?;
            Ok(match fetched.file {
                RepoFileLookup::Found(content) => features::github::RepoFileOutcome::Found(content),
                RepoFileLookup::NotFound => features::github::RepoFileOutcome::NotFound,
            })
        })
    }
}

fn parse_closing_pull_request(
    pull: ClosingPullRequestNode,
) -> Result<features::fixes::tracking::ClosingPullRequest, GithubError> {
    let number = pull.number.try_into().map_err(|_| {
        GithubError::InvalidResponse("a pull request's number must be positive".to_owned())
    })?;
    match (pull.state.as_str(), pull.merged_at) {
        ("OPEN", None) => Ok(features::fixes::tracking::ClosingPullRequest::Open(number)),
        ("CLOSED", None) => Ok(features::fixes::tracking::ClosingPullRequest::Closed(number)),
        ("MERGED", Some(at)) => {
            let at =
                time::OffsetDateTime::parse(&at, &time::format_description::well_known::Rfc3339)
                    .map_err(|error| {
                        GithubError::InvalidResponse(format!("invalid pull mergedAt: {error}"))
                    })?;
            let commit = pull.merge_commit.map(|merged| merged.oid.parse()).transpose().map_err(
                |error| GithubError::InvalidResponse(format!("invalid pull mergeCommit: {error}")),
            )?;
            Ok(features::fixes::tracking::ClosingPullRequest::Merged(
                database::queries::fixes::Merge { pull_request: number, at, commit },
            ))
        },
        (state, _) => Err(GithubError::InvalidResponse(format!(
            "pull request #{} has invalid state {state:?} or inconsistent mergedAt",
            *number
        ))),
    }
}

fn parse_tracked_issue(
    response: TrackedIssueResponse,
    owner: &database::types::GithubLogin,
    repo: &database::types::GithubRepoName,
) -> Result<features::fixes::tracking::TrackedIssue, GithubError> {
    if let Some(error) = response.errors.first() {
        let mut message = error.message.clone();
        message.truncate(message.floor_char_boundary(ERROR_BODY_SNIPPET_MAX_BYTES));
        return Err(GithubError::InvalidResponse(format!("GitHub refused the query: {message}")));
    }
    let found = response.data.and_then(|data| data.repository).and_then(|found| found.issue);
    let Some(issue) = found else {
        return Err(GithubError::InvalidResponse("GitHub has no such issue".to_owned()));
    };
    let is_open = match issue.state.as_str() {
        "OPEN" => true,
        "CLOSED" => false,
        other => {
            return Err(GithubError::InvalidResponse(format!(
                "unexpected GitHub issue state {other:?}"
            )));
        },
    };
    let own = format!("{}/{}", owner.as_str(), repo.as_str());
    let mut closed_by = Vec::new();
    for pull in issue.closed_by_pull_requests_references.nodes.into_iter().flatten() {
        if !pull.repository.name_with_owner.eq_ignore_ascii_case(&own) {
            continue;
        }
        closed_by.push(parse_closing_pull_request(pull)?);
    }
    Ok(features::fixes::tracking::TrackedIssue { is_open, closed_by })
}

fn parse_issue_status_response(
    response: IssueStatusResponse,
) -> Result<features::insights::IssueState, GithubError> {
    match response.state.as_str() {
        "open" => Ok(features::insights::IssueState::Open),
        "closed" => {
            let Some(raw_closed_at) = response.closed_at else {
                return Err(GithubError::InvalidResponse(
                    "closed GitHub issue missing closed_at".to_owned(),
                ));
            };
            let closed_at = time::OffsetDateTime::parse(
                &raw_closed_at,
                &time::format_description::well_known::Rfc3339,
            )
            .map_err(|error| {
                GithubError::InvalidResponse(format!("invalid issue closed_at: {error}"))
            })?;
            Ok(features::insights::IssueState::Closed { closed_at })
        },
        other => {
            Err(GithubError::InvalidResponse(format!("unexpected GitHub issue state {other:?}")))
        },
    }
}

fn parse_pull_request_response(
    response: PullRequestResponse,
) -> Result<PullRequestSnapshot, GithubError> {
    let number_i32 = i32::try_from(response.number).map_err(|_| {
        GithubError::InvalidResponse(format!(
            "GitHub pull request number {} out of range",
            response.number
        ))
    })?;
    let number = database::types::PositiveInteger::try_from(number_i32).map_err(|_| {
        GithubError::InvalidResponse(format!(
            "GitHub pull request number {} must be positive",
            response.number
        ))
    })?;
    let state = match response.state.as_str() {
        "open" => PullRequestState::Open,
        "closed" => PullRequestState::Closed,
        other => {
            return Err(GithubError::InvalidResponse(format!(
                "unexpected GitHub pull request state {other:?}"
            )));
        },
    };
    let head_sha =
        database::types::Commit::try_from(response.head.sha.as_str()).map_err(|err| {
            GithubError::InvalidResponse(format!("invalid pull request head.sha: {err}"))
        })?;
    let base_sha =
        database::types::Commit::try_from(response.base.sha.as_str()).map_err(|err| {
            GithubError::InvalidResponse(format!("invalid pull request base.sha: {err}"))
        })?;
    let Some(base_repo) = response.base.repo else {
        return Err(GithubError::InvalidResponse(
            "GitHub pull request missing base.repo".to_owned(),
        ));
    };
    let base_repo_id = database::types::PositiveBigint::try_from(base_repo.id).map_err(|_| {
        GithubError::InvalidResponse(format!(
            "GitHub pull request base.repo.id {} must be positive",
            base_repo.id
        ))
    })?;
    let head_repo_id = match response.head.repo {
        Some(head_repo) => {
            let id = database::types::PositiveBigint::try_from(head_repo.id).map_err(|_| {
                GithubError::InvalidResponse(format!(
                    "GitHub pull request head.repo.id {} must be positive",
                    head_repo.id
                ))
            })?;
            Some(id)
        },
        None => None,
    };
    let author_login = match response.user {
        Some(user) => Some(database::types::GithubActor::try_from(user.login).map_err(|err| {
            GithubError::InvalidResponse(format!("invalid pull request user.login: {err}"))
        })?),
        None => None,
    };
    Ok(PullRequestSnapshot {
        number,
        state,
        merged: response.merged,
        draft: response.draft,
        author_login,
        head_sha,
        base_sha,
        head_repo_id,
        base_repo_id,
    })
}
fn load_tls_config(
    ca_cert_file: Option<&std::path::Path>,
) -> Result<rustls::ClientConfig, TransportError> {
    let pem_bytes = if let Some(path) = ca_cert_file {
        read_ca_file(path)?
    } else {
        let mut loaded = None;
        for candidate in CA_BUNDLE_CANDIDATES {
            let path = std::path::Path::new(candidate);
            if path.is_file() {
                loaded = Some(read_ca_file(path)?);
                break;
            }
        }
        loaded.ok_or_else(|| {
            TransportError::TlsConfig(
                "no CA certificate bundle found; set SSL_CERT_FILE".to_owned(),
            )
        })?
    };

    let mut roots = rustls::RootCertStore::empty();
    let mut added: usize = 0;
    for parsed in rustls_pki_types::CertificateDer::pem_slice_iter(&pem_bytes) {
        let cert = parsed.map_err(|error| {
            TransportError::TlsConfig(format!("failed to parse CA certificate PEM: {error}"))
        })?;
        roots.add(cert).map_err(|error| {
            TransportError::TlsConfig(format!("invalid CA certificate: {error}"))
        })?;
        added += 1;
    }
    if added == 0 {
        return Err(TransportError::TlsConfig(
            "CA certificate bundle contained zero certificates".to_owned(),
        ));
    }
    #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| TransportError::TlsConfig(format!("TLS protocol setup: {error}")))?
        .with_root_certificates(roots)
        .with_no_client_auth()
        .pipe(Ok)
}

trait Pipe: Sized {
    fn pipe<U>(self, f: impl FnOnce(Self) -> U) -> U {
        f(self)
    }
}

impl<T> Pipe for T {}

fn read_ca_file(path: &std::path::Path) -> Result<Vec<u8>, TransportError> {
    use std::io::Read as _;

    let file = std::fs::File::open(path).map_err(|error| {
        TransportError::TlsConfig(format!("cannot open CA bundle {}: {error}", path.display()))
    })?;
    let limit = u64::try_from(CA_CERT_PEM_BYTES_MAX + 1)
        .unwrap_or_else(|_| unreachable!("CA_CERT_PEM_BYTES_MAX fits in u64"));
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).map_err(|error| {
        TransportError::TlsConfig(format!("cannot read CA bundle {}: {error}", path.display()))
    })?;
    if bytes.len() > CA_CERT_PEM_BYTES_MAX {
        return Err(TransportError::TlsConfig(format!(
            "CA bundle {} exceeds {CA_CERT_PEM_BYTES_MAX} bytes",
            path.display()
        )));
    }
    Ok(bytes)
}

fn truncate_snippet(bytes: &[u8], max_bytes: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    if text.len() <= max_bytes {
        return text.into_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[derive(serde::Deserialize)]
struct GitObject {
    sha: String,
}

#[derive(serde::Deserialize)]
struct GitReference {
    #[serde(rename = "ref")]
    name: String,
    object: GitObject,
}

impl Client {
    async fn resolve_mcp_ref(
        &self,
        project: &database::queries::ci_projects::Project,
        requested: &features::mcp::RequestedRef,
    ) -> Result<Option<database::types::Commit>, GithubError> {
        let (Some(installation), Some(repo_id)) = (project.installation_id, project.github_repo_id)
        else {
            return Ok(None);
        };
        let owner = &project.github_owner;
        let repo = &project.github_repo;
        if self.refresh_repo_id(owner, repo, installation).await? != RepoIdLookup::Found(repo_id) {
            return Ok(None);
        }
        let (token, _) = self
            .get_or_mint_repo_scoped_token(installation, repo, RepoTokenScope::ContentsRead)
            .await?;
        let base = format!("/repos/{}/{}/git", owner.as_str(), repo.as_str());
        let bearer = token.bearer.as_str();
        let object = match requested {
            features::mcp::RequestedRef::Branch(name) => {
                let Some(branch) = name.as_str().strip_prefix("refs/heads/") else {
                    return Ok(None);
                };
                let path = format!("{base}/ref/heads/{branch}");
                let reference: GitReference = self.send_get(&path, bearer).await?;
                if reference.name != name.as_str() {
                    return Ok(None);
                }
                reference.object
            },
            features::mcp::RequestedRef::Sha(sha) => {
                self.send_get(&format!("{base}/commits/{sha}"), bearer).await?
            },
        };
        Ok(object.sha.parse().ok())
    }
}

impl features::mcp::RefResolver for Client {
    fn resolve<'a>(
        &'a self,
        project: &'a database::queries::ci_projects::Project,
        requested: &'a features::mcp::RequestedRef,
    ) -> std::pin::Pin<Box<dyn Future<Output = Option<database::types::Commit>> + Send + 'a>> {
        Box::pin(async move {
            match tokio::time::timeout(OPERATION_TIMEOUT, self.resolve_mcp_ref(project, requested))
                .await
            {
                Ok(Ok(sha)) => sha,
                Ok(Err(error)) => {
                    tracing::warn!(reason = %error.operator_summary(), "MCP ref lookup failed");
                    None
                },
                Err(_) => None,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    const TEST_CA_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIIBiTCCAS6gAwIBAgITZQQ10SPj41DQzv+LgUPHyoIXTzAKBggqhkjOPQQDAjAa
MRgwFgYDVQQDDA9nYXJpbXBvLXRlc3QtY2EwHhcNMjYxMjE1MDAzNDM5WhcNMzYx
MjEyMDAzNDM5WjAaMRgwFgYDVQQDDA9nYXJpbXBvLXRlc3QtY2EwWTATBgcqhkjO
PQIBBggqhkjOPQMBBwNCAARt+6tW7KhiQc1ntNT1igaYrp3YW7ZMNjreg+TQBjOq
Ufs6oABKc2uZU8CV6KdFmPgbnAvMlwFo/HeZLvt678Xuo1MwUTAdBgNVHQ4EFgQU
dC4w9MOOb7ZoFfnVCZb1DTUPZAYwHwYDVR0jBBgwFoAUdC4w9MOOb7ZoFfnVCZb1
DTUPZAYwDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNJADBGAiEA3MLq7BJs
69KwCZ1g+GBf8AdD7WP8RmdtGLP28gHnbfsCIQCZdodrhMue2b9hfKlR6LZEGgCk
fkNCo6xzgu++DC8bJw==
-----END CERTIFICATE-----
";

    #[test]
    fn api_base_url_rejects_whitespace_control_and_invalid_tls_host() {
        assert!("https://api.github.com".parse::<crate::github::client::ApiBaseUrl>().is_ok());
        assert!(
            "https://api.github.com/v1 bad".parse::<crate::github::client::ApiBaseUrl>().is_err()
        );
        assert!(
            "https://api.github.com/v1\r\nX-Inject: 1"
                .parse::<crate::github::client::ApiBaseUrl>()
                .is_err()
        );
        assert!("https://bad..host".parse::<crate::github::client::ApiBaseUrl>().is_err());
    }

    #[test]
    fn the_next_page_cursor_comes_from_the_link_header_alone() {
        let cursor = |link: &str| {
            let mut headers = http::HeaderMap::new();
            headers.insert(http::header::LINK, link.parse().unwrap());
            crate::github::client::next_cursor(&headers)
        };
        assert_eq!(crate::github::client::next_cursor(&http::HeaderMap::new()).unwrap(), None);
        let page = "https://api.github.com/app/hook/deliveries";
        let both = format!(
            "<{page}?per_page=100&cursor=v1_9>; rel=\"prev\", \
             <{page}?per_page=100&cursor=v1_12077215967>; rel=\"next\""
        );
        assert_eq!(cursor(&both).unwrap().as_deref(), Some("v1_12077215967"));
        assert_eq!(cursor(&format!("<{page}?cursor=v1_9>; rel=\"prev\"")).unwrap(), None);
        let long = "a".repeat(crate::github::client::HOOK_CURSOR_MAX_LEN + 1);
        for unusable in ["", "cursor=", "cursor=a/b", "page=2", &format!("cursor={long}")] {
            let link = format!("<{page}?{unusable}>; rel=\"next\"");
            assert!(cursor(&link).is_err(), "{unusable}");
        }
    }

    #[test]
    fn check_run_state_serializes_github_wire_shape() {
        let queued = serde_json::to_value(&crate::github::client::CheckRunState::Queued).unwrap();
        assert_eq!(queued, serde_json::json!({ "status": "queued" }));

        let in_progress = serde_json::to_value(&crate::github::client::CheckRunState::InProgress {
            started_at: Some("2026-12-13T12:00:00Z".to_owned()),
        })
        .unwrap();
        assert_eq!(
            in_progress,
            serde_json::json!({
                "status": "in_progress",
                "started_at": "2026-12-13T12:00:00Z"
            })
        );

        let completed = serde_json::to_value(&crate::github::client::CheckRunState::Completed {
            started_at: Some("2026-12-13T12:00:00Z".to_owned()),
            completed_at: "2026-12-13T12:01:00Z".to_owned(),
            conclusion: features::github::CheckRunConclusion::Success,
        })
        .unwrap();
        assert_eq!(
            completed,
            serde_json::json!({
                "status": "completed",
                "started_at": "2026-12-13T12:00:00Z",
                "completed_at": "2026-12-13T12:01:00Z",
                "conclusion": "success"
            })
        );
    }

    #[tokio::test]
    async fn http_transport_reuses_keep_alive_connection_and_reconnects_on_close() {
        use tokio::io::AsyncReadExt as _;
        use tokio::io::AsyncWriteExt as _;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let accepts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let accepts_server = std::sync::Arc::clone(&accepts);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let count = accepts_server.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                tokio::spawn(async move {
                    let mut buf = [0_u8; 4096];
                    for req_idx in 0..3_usize {
                        let Ok(read) = stream.read(&mut buf).await else {
                            break;
                        };
                        if read == 0 {
                            break;
                        }
                        let close = count == 1 && req_idx == 2;
                        let body = format!("{count}:{req_idx}");
                        let conn_header = if close { "close" } else { "keep-alive" };
                        let reply = format!(
                            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\
                             connection: {conn_header}\r\n\r\n{body}",
                            body.len()
                        );
                        if stream.write_all(reply.as_bytes()).await.is_err() {
                            break;
                        }
                        if close {
                            break;
                        }
                    }
                });
            }
        });

        let base_url: crate::github::client::ApiBaseUrl =
            format!("http://127.0.0.1:{}", addr.port()).parse().unwrap();
        let transport = crate::github::client::HttpTransport::new(
            base_url,
            None,
            std::time::Duration::from_secs(2),
            4096,
        )
        .unwrap();

        let mut bodies = Vec::new();
        for _ in 0..4 {
            let (status, body) = transport
                .send(crate::github::client::TransportRequest {
                    method: http::Method::GET,
                    path_and_query: "/ping",
                    auth_header: Some((
                        http::header::AUTHORIZATION,
                        http::HeaderValue::from_static("Bearer test"),
                    )),
                    accept: "application/json",
                    user_agent: "garimpo-test",
                    extra_headers: &[],
                    json_body: None,
                })
                .await
                .unwrap();
            assert_eq!(status, http::StatusCode::OK);
            bodies.push(String::from_utf8(body.to_vec()).unwrap());
        }
        assert_eq!(bodies, ["1:0", "1:1", "1:2", "2:0"]);
        assert_eq!(accepts.load(std::sync::atomic::Ordering::SeqCst), 2);
        server.abort();
    }

    #[derive(Debug, Clone)]
    struct RecordedGithubRequest {
        method: String,
        path: String,
        auth: String,
        body: serde_json::Value,
    }

    struct MockIssueGithubState {
        requests: std::sync::Mutex<Vec<RecordedGithubRequest>>,
        revoked_tokens: std::sync::Mutex<std::collections::BTreeSet<String>>,
        next_token_id: std::sync::atomic::AtomicUsize,
    }

    impl MockIssueGithubState {
        fn new() -> std::sync::Arc<Self> {
            std::sync::Arc::new(Self {
                requests: std::sync::Mutex::new(Vec::new()),
                revoked_tokens: std::sync::Mutex::new(std::collections::BTreeSet::new()),
                next_token_id: std::sync::atomic::AtomicUsize::new(0),
            })
        }

        fn recorded(&self) -> Vec<RecordedGithubRequest> {
            self.requests.lock().unwrap().clone()
        }

        fn revoke(&self, token: &str) {
            let _ = self.revoked_tokens.lock().unwrap().insert(token.to_owned());
        }
    }

    async fn spawn_mock_issue_github(
        state: std::sync::Arc<MockIssueGithubState>,
    ) -> (crate::github::client::Client, tokio::task::JoinHandle<()>) {
        let app = axum::Router::new().fallback(
            move |method: http::Method,
                  uri: http::Uri,
                  headers: http::HeaderMap,
                  body: bytes::Bytes| async move {
                let path = uri.path();
                let auth = headers[http::header::AUTHORIZATION].to_str().unwrap();
                state.requests.lock().unwrap().push(RecordedGithubRequest {
                    method: method.to_string(),
                    path: path.to_owned(),
                    auth: auth.to_owned(),
                    body: if body.is_empty() {
                        serde_json::Value::Null
                    } else {
                        serde_json::from_slice(&body).unwrap()
                    },
                });
                let (status, payload) = if method == http::Method::POST
                    && path.starts_with("/app/installations/")
                    && path.ends_with("/access_tokens")
                    && path != "/app/installations/9999/access_tokens"
                {
                    let id =
                        state.next_token_id.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    (
                        http::StatusCode::CREATED,
                        serde_json::json!({ "token": format!("ghs_issue_token_{id}") }),
                    )
                } else if method == http::Method::GET && path.ends_with("/installation") {
                    (http::StatusCode::OK, serde_json::json!({ "id": 7001 }))
                } else if method == http::Method::GET
                    && path.contains("/issues/")
                    && !path.ends_with("/404")
                {
                    let bearer = auth.strip_prefix("Bearer ").unwrap();
                    if state.revoked_tokens.lock().unwrap().contains(bearer) {
                        (
                            http::StatusCode::UNAUTHORIZED,
                            serde_json::json!({ "message": "Bad credentials" }),
                        )
                    } else if path.ends_with("/1") {
                        (
                            http::StatusCode::OK,
                            serde_json::json!({ "state": "open", "closed_at": null }),
                        )
                    } else {
                        (
                            http::StatusCode::OK,
                            serde_json::json!({
                                "state": "closed", "closed_at": "2026-12-13T12:00:00Z"
                            }),
                        )
                    }
                } else if method == http::Method::POST && path == "/graphql" {
                    let pull = |number: i32, state: &str, repo: &str| {
                        serde_json::json!({
                            "number": number, "state": state,
                            "repository": { "nameWithOwner": repo }
                        })
                    };
                    let asked: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let answer = if asked["variables"]["number"] == 404 {
                        serde_json::json!({
                            "data": { "repository": { "issue": null } },
                            "errors": [{ "message": "Could not resolve to an Issue" }]
                        })
                    } else {
                        serde_json::json!({ "data": { "repository": { "issue": {
                            "state": "OPEN",
                            "closedByPullRequestsReferences": { "nodes": [
                                pull(7, "OPEN", "lorenzolfm/garimpo"),
                                pull(8, "OPEN", "someone/fork"),
                                null
                            ] }
                        } } } })
                    };
                    (http::StatusCode::OK, answer)
                } else if method == http::Method::POST && path.ends_with("/issues") {
                    let bearer = auth.strip_prefix("Bearer ").unwrap();
                    if state.revoked_tokens.lock().unwrap().contains(bearer) {
                        (
                            http::StatusCode::UNAUTHORIZED,
                            serde_json::json!({ "message": "Bad credentials" }),
                        )
                    } else {
                        (
                            http::StatusCode::CREATED,
                            serde_json::json!({
                                "number": 321,
                                "html_url": "https://github.com/lorenzolfm/garimpo/issues/321"
                            }),
                        )
                    }
                } else {
                    (http::StatusCode::NOT_FOUND, serde_json::json!({ "message": "not found" }))
                };
                (status, axum::Json(payload))
            },
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let api_base: crate::github::client::ApiBaseUrl =
            format!("http://127.0.0.1:{}", addr.port()).parse().unwrap();
        let details_base: crate::github::client::DetailsBaseUrl =
            "https://garimpo.example.test".parse().unwrap();
        let client = crate::github::client::Client::new(
            database::types::PositiveBigint::try_from(123_456).unwrap(),
            crate::github::jwt::tests::test_private_key(),
            api_base,
            details_base,
            None,
        )
        .unwrap();
        (client, server)
    }

    #[tokio::test]
    async fn open_issue_mints_issues_write_token_and_returns_created_issue() {
        let state = MockIssueGithubState::new();
        let (client, server) = spawn_mock_issue_github(std::sync::Arc::clone(&state)).await;
        *client.cached_jwt.lock().await = Some(super::CachedToken {
            token: zeroize::Zeroizing::new("cached-app-jwt".to_owned()),
            expires_at: tokio::time::Instant::now() + super::JWT_CACHE_TTL,
        });
        let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
        let repo = database::types::GithubRepoName::try_from("garimpo").unwrap();
        let installation_id = Some(database::types::PositiveBigint::try_from(7001).unwrap());
        let labels = vec!["garimpo-insight".to_owned(), "signal:metrics".to_owned()];

        let opened = client
            .open_issue(
                &owner,
                &repo,
                installation_id,
                "Speed up slowest check",
                "## Why\nSlow check",
                &labels,
            )
            .await
            .unwrap();
        assert_eq!(*opened.number, 321);
        assert_eq!(opened.url, "https://github.com/lorenzolfm/garimpo/issues/321");

        let requests = state.recorded();
        let token_req =
            requests.iter().find(|r| r.path.ends_with("/access_tokens")).expect("minted token");
        assert_eq!(token_req.body["permissions"]["issues"], "write");
        let post_req = requests
            .iter()
            .find(|r| r.method == "POST" && r.path == "/repos/lorenzolfm/garimpo/issues")
            .expect("posted issue");
        assert_eq!(post_req.body["title"], "Speed up slowest check");
        assert_eq!(
            post_req.body["labels"],
            serde_json::json!(["garimpo-insight", "signal:metrics"])
        );
        server.abort();
    }

    #[test]
    fn only_an_answer_that_rules_out_an_issue_is_a_refusal() {
        let status = |status| super::GithubError::HttpStatus { status, body: String::new() };
        for (error, is_refusal) in [
            (status(403), true),
            (status(422), true),
            (status(502), false),
            (super::GithubError::Timeout, false),
            (super::GithubError::Transport("reset".to_owned()), false),
            (super::GithubError::InvalidResponse("no number".to_owned()), false),
        ] {
            let opened = super::issue_open_error(&error);
            let refused = matches!(opened, features::insights::IssueOpenError::Refused(_));
            assert_eq!(refused, is_refusal, "{error}");
        }
    }

    #[test]
    fn a_closing_pull_request_has_a_merge_time_exactly_when_merged() {
        let parse = |state: &str, at: Option<&str>, oid: Option<&str>| {
            let pull = serde_json::json!({
                "number": 8, "state": state, "mergedAt": at,
                "mergeCommit": oid.map(|oid| serde_json::json!({ "oid": oid })),
                "repository": { "nameWithOwner": "acme/shop" }
            });
            super::parse_closing_pull_request(serde_json::from_value(pull).unwrap())
        };
        let at = Some("1970-01-01T00:00:00Z");
        let sha = "a".repeat(40);
        let number = 8.try_into().unwrap();
        for state in ["OPEN", "CLOSED"] {
            assert!(parse(state, at, None).is_err());
        }
        assert!(parse("MERGED", None, Some(&sha)).is_err());
        assert!(parse("MERGED", Some("invalid"), None).is_err());
        assert!(parse("MERGED", at, Some("invalid")).is_err());
        assert!(parse("UNKNOWN", None, None).is_err());
        assert_eq!(
            parse("CLOSED", None, None).unwrap(),
            features::fixes::tracking::ClosingPullRequest::Closed(number)
        );
        for oid in [None, Some(sha.as_str())] {
            let merge = database::queries::fixes::Merge {
                pull_request: number,
                at: time::OffsetDateTime::UNIX_EPOCH,
                commit: oid.map(|raw| raw.parse().unwrap()),
            };
            assert_eq!(
                parse("MERGED", at, oid).unwrap(),
                features::fixes::tracking::ClosingPullRequest::Merged(merge)
            );
        }
    }

    #[tokio::test]
    async fn a_tracked_issue_names_the_pull_requests_of_its_repository_that_close_it() {
        let state = MockIssueGithubState::new();
        let (client, server) = spawn_mock_issue_github(std::sync::Arc::clone(&state)).await;
        let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
        let repo = database::types::GithubRepoName::try_from("Garimpo").unwrap();
        let installation = Some(database::types::PositiveBigint::try_from(7001).unwrap());
        let track = async |number: i32| {
            client.track_issue(&owner, &repo, installation, number.try_into().unwrap()).await
        };

        let issue = track(3).await.unwrap();
        let open = features::fixes::tracking::ClosingPullRequest::Open(7.try_into().unwrap());
        assert_eq!(
            issue,
            features::fixes::tracking::TrackedIssue { is_open: true, closed_by: vec![open] }
        );
        let error = track(404).await.unwrap_err();
        assert!(error.to_string().contains("Could not resolve"), "{error}");

        let requests = state.recorded();
        let minted: Vec<_> =
            requests.iter().filter(|sent| sent.path.ends_with("/access_tokens")).collect();
        assert_eq!(minted.len(), 1);
        assert_eq!(
            minted[0].body["permissions"],
            serde_json::json!({ "issues": "read", "pull_requests": "read" })
        );
        server.abort();
    }

    #[tokio::test]
    async fn fetch_issue_state_caches_jwt_and_repo_scoped_issue_token() {
        let state = MockIssueGithubState::new();
        let (client, server) = spawn_mock_issue_github(std::sync::Arc::clone(&state)).await;
        *client.cached_jwt.lock().await = Some(super::CachedToken {
            token: zeroize::Zeroizing::new("cached-app-jwt".to_owned()),
            expires_at: tokio::time::Instant::now() + super::JWT_CACHE_TTL,
        });
        let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
        let repo_lower = database::types::GithubRepoName::try_from("garimpo").unwrap();
        let repo_mixed = database::types::GithubRepoName::try_from("Garimpo").unwrap();
        let other_repo = database::types::GithubRepoName::try_from("other-repo").unwrap();
        let inst_id = database::types::PositiveBigint::try_from(7_001).unwrap();

        let state_1 = client
            .fetch_issue_state(
                &owner,
                &repo_lower,
                Some(inst_id),
                database::types::PositiveInteger::try_from(1).unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(state_1, features::insights::IssueState::Open);

        let state_2 = client
            .fetch_issue_state(
                &owner,
                &repo_lower,
                Some(inst_id),
                database::types::PositiveInteger::try_from(2).unwrap(),
            )
            .await
            .unwrap();
        assert!(matches!(state_2, features::insights::IssueState::Closed { .. }));

        let state_3 = client
            .fetch_issue_state(
                &owner,
                &repo_mixed,
                Some(inst_id),
                database::types::PositiveInteger::try_from(3).unwrap(),
            )
            .await
            .unwrap();
        assert!(matches!(state_3, features::insights::IssueState::Closed { .. }));

        let state_other = client
            .fetch_issue_state(
                &owner,
                &other_repo,
                Some(inst_id),
                database::types::PositiveInteger::try_from(1).unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(state_other, features::insights::IssueState::Open);

        let recorded = state.recorded();
        let mints: Vec<&RecordedGithubRequest> =
            recorded.iter().filter(|req| req.method == "POST").collect();
        let gets: Vec<&RecordedGithubRequest> =
            recorded.iter().filter(|req| req.method == "GET").collect();

        assert_eq!(mints.len(), 2);
        assert_eq!(mints[0].auth, "Bearer cached-app-jwt");
        assert_eq!(mints[0].auth, mints[1].auth);
        assert_eq!(
            mints[0].body,
            serde_json::json!({
                "repositories": ["garimpo"],
                "permissions": { "issues": "read" }
            })
        );
        assert_eq!(
            mints[1].body,
            serde_json::json!({
                "repositories": ["other-repo"],
                "permissions": { "issues": "read" }
            })
        );
        assert_eq!(gets.len(), 4);
        assert_eq!(gets[0].auth, "Bearer ghs_issue_token_1");
        assert_eq!(gets[1].auth, "Bearer ghs_issue_token_1");
        assert_eq!(gets[2].auth, "Bearer ghs_issue_token_1");
        assert_eq!(gets[3].auth, "Bearer ghs_issue_token_2");

        server.abort();
    }

    #[tokio::test]
    async fn fetch_issue_state_retries_once_on_401_for_cached_issue_token() {
        let state = MockIssueGithubState::new();
        let (client, server) = spawn_mock_issue_github(std::sync::Arc::clone(&state)).await;
        let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
        let repo = database::types::GithubRepoName::try_from("garimpo").unwrap();
        let inst_id = database::types::PositiveBigint::try_from(7_001).unwrap();

        let first = client
            .fetch_issue_state(
                &owner,
                &repo,
                Some(inst_id),
                database::types::PositiveInteger::try_from(1).unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(first, features::insights::IssueState::Open);

        state.revoke("ghs_issue_token_1");

        let second = client
            .fetch_issue_state(
                &owner,
                &repo,
                Some(inst_id),
                database::types::PositiveInteger::try_from(2).unwrap(),
            )
            .await
            .unwrap();
        assert!(matches!(second, features::insights::IssueState::Closed { .. }));

        let third = client
            .fetch_issue_state(
                &owner,
                &repo,
                Some(inst_id),
                database::types::PositiveInteger::try_from(3).unwrap(),
            )
            .await
            .unwrap();
        assert!(matches!(third, features::insights::IssueState::Closed { .. }));

        let recorded = state.recorded();
        let mints: Vec<&RecordedGithubRequest> =
            recorded.iter().filter(|req| req.method == "POST").collect();
        let gets: Vec<&RecordedGithubRequest> =
            recorded.iter().filter(|req| req.method == "GET").collect();

        assert_eq!(mints.len(), 2);
        assert_eq!(mints[0].auth, mints[1].auth);
        assert_eq!(gets.len(), 4);
        assert_eq!(gets[0].auth, "Bearer ghs_issue_token_1");
        assert_eq!(gets[1].auth, "Bearer ghs_issue_token_1");
        assert_eq!(gets[2].auth, "Bearer ghs_issue_token_2");
        assert_eq!(gets[3].auth, "Bearer ghs_issue_token_2");

        server.abort();
    }

    #[tokio::test]
    async fn missing_issue_keeps_other_repository_tokens_and_stale_mint_refreshes_installation() {
        let state = MockIssueGithubState::new();
        let (client, server) = spawn_mock_issue_github(std::sync::Arc::clone(&state)).await;
        let owner = database::types::GithubLogin::try_from("owner").unwrap();
        let repo = database::types::GithubRepoName::try_from("repo").unwrap();
        let sibling = database::types::GithubRepoName::try_from("sibling").unwrap();
        let previous_installation = database::types::PositiveBigint::try_from(9999).unwrap();
        let current = database::types::PositiveBigint::try_from(7001).unwrap();
        let issue = database::types::PositiveInteger::try_from(1).unwrap();
        let missing = database::types::PositiveInteger::try_from(404).unwrap();

        client
            .fetch_issue_state(&owner, &sibling, Some(previous_installation), issue)
            .await
            .unwrap();
        client.fetch_issue_state(&owner, &repo, Some(current), issue).await.unwrap();
        let error =
            client.fetch_issue_state(&owner, &repo, Some(current), missing).await.unwrap_err();
        assert!(matches!(error, super::GithubError::HttpStatus { status: 404, .. }));
        client.fetch_issue_state(&owner, &sibling, Some(current), issue).await.unwrap();

        let recorded = state.recorded();
        assert_eq!(recorded.iter().filter(|req| req.path.ends_with("/installation")).count(), 2);
        let sibling_gets: Vec<_> =
            recorded.iter().filter(|req| req.path.contains("/sibling/issues/")).collect();
        assert_eq!(sibling_gets.len(), 2);
        assert_eq!(sibling_gets[0].auth, sibling_gets[1].auth);
        server.abort();
    }

    #[test]
    fn issue_token_slots_expire_at_ttl_and_late_rejections_preserve_the_replacement() {
        let mut cache = super::RepoTokenCache::new();
        let now = tokio::time::Instant::now();
        let repo = database::types::GithubRepoName::try_from("repo").unwrap();
        let key =
            super::RepoTokenKey::new(database::types::PositiveBigint::try_from(1).unwrap(), &repo);
        let old = cache.slot(key.clone(), now);
        let rejected = super::RepoToken {
            key: key.clone(),
            bearer: std::sync::Arc::new(zeroize::Zeroizing::new("same credential".to_owned())),
        };
        old.set(std::sync::Arc::clone(&rejected.bearer)).unwrap();
        let expires = now + super::TOKEN_CACHE_TTL;
        let hit = cache.slot(key.clone(), expires - std::time::Duration::from_nanos(1));
        assert!(std::sync::Arc::ptr_eq(&old, &hit));
        let replacement = cache.slot(key.clone(), expires);
        assert!(!std::sync::Arc::ptr_eq(&old, &replacement));
        replacement.set(std::sync::Arc::new((*rejected.bearer).clone())).unwrap();
        cache.remove_rejected(&rejected);
        assert!(std::sync::Arc::ptr_eq(&replacement, &cache.slot(key, expires)));
    }

    #[tokio::test]
    async fn evict_cached_token_clears_all_issue_tokens_for_installation() {
        let state = MockIssueGithubState::new();
        let (client, server) = spawn_mock_issue_github(std::sync::Arc::clone(&state)).await;
        let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
        let repo_a = database::types::GithubRepoName::try_from("repo-a").unwrap();
        let repo_b = database::types::GithubRepoName::try_from("repo-b").unwrap();
        let inst_100 = database::types::PositiveBigint::try_from(100).unwrap();
        let inst_200 = database::types::PositiveBigint::try_from(200).unwrap();
        let issue = database::types::PositiveInteger::try_from(1).unwrap();

        let _ = client.fetch_issue_state(&owner, &repo_a, Some(inst_100), issue).await.unwrap();
        let _ = client.fetch_issue_state(&owner, &repo_b, Some(inst_100), issue).await.unwrap();
        let _ = client.fetch_issue_state(&owner, &repo_a, Some(inst_200), issue).await.unwrap();

        client.evict_all_cached_tokens(inst_100).await;

        let _ = client.fetch_issue_state(&owner, &repo_a, Some(inst_100), issue).await.unwrap();
        let _ = client.fetch_issue_state(&owner, &repo_b, Some(inst_100), issue).await.unwrap();
        let _ = client.fetch_issue_state(&owner, &repo_a, Some(inst_200), issue).await.unwrap();

        let recorded = state.recorded();
        let mints: Vec<&RecordedGithubRequest> =
            recorded.iter().filter(|req| req.method == "POST").collect();
        assert_eq!(mints.len(), 5);
        assert_eq!(mints[3].path, "/app/installations/100/access_tokens");
        assert_eq!(mints[4].path, "/app/installations/100/access_tokens");

        server.abort();
    }

    #[test]
    fn bounded_repo_cache_evicts_oldest_entry_and_updates_in_place() {
        let mut cache = crate::github::client::BoundedRepoCache::<_, i64, 2>::new();
        let t0 = tokio::time::Instant::now();
        let t1 = t0 + std::time::Duration::from_secs(1);
        let t2 = t0 + std::time::Duration::from_secs(2);
        let t3 = t0 + std::time::Duration::from_secs(3);

        let owner_lower = database::types::GithubLogin::try_from("acme").unwrap();
        let owner_mixed = database::types::GithubLogin::try_from("Acme").unwrap();
        let alpha = database::types::GithubRepoName::try_from("alpha").unwrap();
        let alpha_upper = database::types::GithubRepoName::try_from("Alpha").unwrap();
        let beta = database::types::GithubRepoName::try_from("beta").unwrap();
        let gamma = database::types::GithubRepoName::try_from("gamma").unwrap();

        let key_a = crate::github::client::RepoCacheKey::new(&owner_lower, &alpha);
        let key_a_mixed = crate::github::client::RepoCacheKey::new(&owner_mixed, &alpha_upper);
        let key_b = crate::github::client::RepoCacheKey::new(&owner_lower, &beta);
        let key_c = crate::github::client::RepoCacheKey::new(&owner_lower, &gamma);

        cache.insert(key_a.clone(), 10_i64, t0);
        cache.insert(key_b.clone(), 20_i64, t1);
        assert_eq!(cache.get(&key_a_mixed), Some(10));
        assert_eq!(cache.get(&key_b), Some(20));

        cache.insert(key_a_mixed.clone(), 11_i64, t2);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.get(&key_a), Some(11));
        assert_eq!(cache.get(&key_b), Some(20));

        cache.insert(key_c.clone(), 30_i64, t3);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.get(&key_a), Some(11));
        assert_eq!(cache.get(&key_b), None);
        assert_eq!(cache.get(&key_c), Some(30));

        assert_eq!(cache.remove(&key_a), Some(11));
        assert_eq!(cache.get(&key_a), None);
        assert_eq!(cache.len(), 1);
    }

    #[tokio::test]
    async fn repo_scoped_token_minting_reuses_cached_jwt_across_permissions() {
        const TEST_PKCS1_BODY: &str = concat!(
            "MIIEowIBAAKCAQEAsLlVmiqtgAiSOIzJwUXwnNgXTW7g9ylwlWY9cif/Iws20EJ5",
            "6uYBxto4b1eq6VjHeb/OHVyk3Aq/LkOqC3zVJ0IvRTIK2xAU4o6OhAoSY1nb0wdd",
            "kIox2uPp3Zji9WnfuZ6Qr7zsCEKAEvLOE2KMcvp+865SCk/UBC1KjFbgnRDOM5yF",
            "DAFIIh3Qlg3MwajY5iq+VDFHblDcZXCocbmQFk1Q138tpPYYDN5srXYpzBp+r4TH",
            "qDyL9iihactCn4I0wgSDWCSZpYMpbXO/6CwqubPwIBoHZneKbqdwgm/z4KvSnjN3",
            "fXUip0aR2hncJ6Sq2Miz+eY/EkjqQG7InzYNBwIDAQABAoIBABf0x7niVyqn/spT",
            "q3XbuUZJtL72bOCUaYKXHXVAHsHtXzzUBhrlmxANvOC7DZwcQM4sRhCM4nxBqLDo",
            "00BDZ9GukyHaKsaPY4VitccIZn25TKdKtFBHq4J0qtszQnDqLT3IVOy9u3FTMnFf",
            "ILhX/5oGgvcdhlmHgMIgMZ7cmA4yYwz7oa0ogXjtbFYp/edh5kEqcai7pNt8h/M4",
            "ZmOu0bnwf5ucHxtK5WvkywZzh63bru3M0+XNuJ2tkLb96zvTkqcAqylX3cQu6g3O",
            "ztClFMcZJoxOD5S4qIpzJ72P4ahwMklS3xKnUQngC2LQksP/ubznaEI+dYTBlyLh",
            "2sQ7KsECgYEA6wz35Qo9S4nbezstJT+GR7MVWRccF4MPPQElwbSAnP/dJnx7XuCX",
            "gQ+62ark0ZPnFINkc9MtXxZD1xO+BgFbZBHnFhCPQFPVioAhWOqp64OA/H3ZRsOn",
            "7yIgPLqzUq2bzvarq9ygtQc4LbDxUcajtzbv3BaqAtIpeRY22YLc7w8CgYEAwHmO",
            "L/K37Gqlie1Pa6WkTn0thPWyedPu4TbeZF+1gjkRfVeQlM50eCITH2wwzska9Mqe",
            "1ncSrcGhwN5VGNX5Nve2jLBFRDl0CjdpUl+3V6RzViReJd9RPdiU+IOghyQGXnAr",
            "sERR1/qfPbIXqqLc0v6Z4EEYvbbBKOGS8dEkAokCgYAh7qRWz0yb/BHQT3Gr/+it",
            "rx+01c47YrMvdlvyA9HRWGqfpLbWsouMmS27QJ151+UzI+i7g8/3+yneAb6b9VQx",
            "NRhsKgXUHoYkUWz+/hl7o2dai/xy58n1jrKisb0zgVaN4TRVQit9Fsa4aePcj1WR",
            "HIAyAJ+Yeqh8D4XpjqfAZwKBgQCR55NxpXznKrDyLYLXB2nWVe37rITu9UlQUFel",
            "nyfo33nymj5vj1Ga/7mfSFR3bNuSVUazLPBr5yzHF8NKYGna0U0AuV7IqQTd+cNN",
            "PmGtfmwwEMGN1Aux5kyHVsCJsTViwYVcyW2BW+r6ydZG886R446iALbQmYkzhEvw",
            "I6o4gQKBgH6mGwLYH0ri8WNrOwlGp1yZKR1Yh49nDcWbgB3vWeqHgpnqm0d2Tme9",
            "gHMD4cnG+pdSSXpZHVLyuy2tIzPbtzotLfnB739WS+IH/kJvw/3sMSYtsA40q05t",
            "0XeOVQY63S8dsNCZuRLu5H6f1AquwhM+Ht62I2QyPsaLvSQVFPK4",
        );

        struct RecordedTokenRequest {
            method: http::Method,
            path: String,
            authorization: String,
            body: serde_json::Value,
        }

        type RecordedTokenRequests = std::sync::Arc<tokio::sync::Mutex<Vec<RecordedTokenRequest>>>;

        let captured: RecordedTokenRequests =
            std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let app = axum::Router::new()
            .fallback(
                async |axum::extract::State(state): axum::extract::State<RecordedTokenRequests>,
                       method: http::Method,
                       uri: http::Uri,
                       headers: http::HeaderMap,
                       body: bytes::Bytes| {
                    let authorization = headers
                        .get(http::header::AUTHORIZATION)
                        .and_then(|value| value.to_str().ok())
                        .unwrap()
                        .to_owned();
                    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let mut guard = state.lock().await;
                    let idx = guard.len();
                    guard.push(RecordedTokenRequest {
                        method,
                        path: uri.path().to_owned(),
                        authorization,
                        body,
                    });
                    (
                        http::StatusCode::CREATED,
                        axum::Json(serde_json::json!({ "token": format!("ghs_scoped_{idx}") })),
                    )
                },
            )
            .with_state(std::sync::Arc::clone(&captured));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            drop(axum::serve(listener, app).await);
        });

        let pem = format!(
            "-----BEGIN RSA PRIVATE KEY-----\n{TEST_PKCS1_BODY}\n-----END RSA PRIVATE KEY-----\n"
        );
        let key = crate::github::jwt::AppPrivateKey::from_pem(&pem).unwrap();
        let api_base: crate::github::client::ApiBaseUrl =
            format!("http://127.0.0.1:{}", addr.port()).parse().unwrap();
        let details_base: crate::github::client::DetailsBaseUrl =
            "https://garimpo.example.test".parse().unwrap();
        let client = crate::github::client::Client::new(
            database::types::PositiveBigint::try_from(123_456).unwrap(),
            key,
            api_base,
            details_base,
            None,
        )
        .unwrap();
        let installation_id = database::types::PositiveBigint::try_from(777).unwrap();
        let repo = database::types::GithubRepoName::try_from("garimpo").unwrap();

        let clone_token = client.mint_clone_token(installation_id, &repo).await.unwrap();
        let issues_token = client
            .mint_repo_scoped_token(installation_id, &repo, super::RepoTokenScope::IssuesRead)
            .await
            .unwrap();
        assert_eq!(clone_token.as_str(), "ghs_scoped_0");
        assert_eq!(issues_token.as_str(), "ghs_scoped_1");

        let recorded = captured.lock().await;
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0].method, http::Method::POST);
        assert_eq!(recorded[1].method, http::Method::POST);
        assert_eq!(recorded[0].path, "/app/installations/777/access_tokens");
        assert_eq!(recorded[1].path, "/app/installations/777/access_tokens");
        assert!(recorded[0].authorization.starts_with("Bearer "));
        assert_eq!(recorded[0].authorization, recorded[1].authorization);
        assert_eq!(
            recorded[0].body,
            serde_json::json!({
                "repositories": ["garimpo"],
                "permissions": { "contents": "read" }
            })
        );
        assert_eq!(
            recorded[1].body,
            serde_json::json!({
                "repositories": ["garimpo"],
                "permissions": { "issues": "read" }
            })
        );
        drop(recorded);
        server.abort();
    }

    #[test]
    fn shared_tls_loads_ca_bundle_once_and_reuses_arc_across_https_transports() {
        let path = std::env::temp_dir()
            .join(format!("garimpo-shared-tls-test-{}.pem", std::process::id()));
        std::fs::write(&path, TEST_CA_PEM).unwrap();

        let mut tls = crate::github::client::SharedTls::new(Some(&path));
        let plain = crate::github::client::HttpTransport::new_with_tls(
            "http://127.0.0.1:8080".parse().unwrap(),
            &mut tls,
            std::time::Duration::from_secs(2),
            4096,
        )
        .unwrap();
        assert!(plain.tls_config().is_none());

        let first = crate::github::client::HttpTransport::new_with_tls(
            "https://grafana.example".parse().unwrap(),
            &mut tls,
            std::time::Duration::from_secs(2),
            4096,
        )
        .unwrap();
        std::fs::remove_file(&path).unwrap();

        let second = crate::github::client::HttpTransport::new_with_tls(
            "https://api.github.com".parse().unwrap(),
            &mut tls,
            std::time::Duration::from_secs(2),
            4096,
        )
        .unwrap();
        let first_cfg = first.tls_config().unwrap();
        let second_cfg = second.tls_config().unwrap();
        assert!(std::sync::Arc::ptr_eq(first_cfg, second_cfg));
    }

    #[tokio::test]
    async fn fetch_repo_file_caches_contents_token_handles_404_and_enforces_bounds() {
        const TEST_PKCS1_BODY: &str = concat!(
            "MIIEowIBAAKCAQEAsLlVmiqtgAiSOIzJwUXwnNgXTW7g9ylwlWY9cif/Iws20EJ5",
            "6uYBxto4b1eq6VjHeb/OHVyk3Aq/LkOqC3zVJ0IvRTIK2xAU4o6OhAoSY1nb0wdd",
            "kIox2uPp3Zji9WnfuZ6Qr7zsCEKAEvLOE2KMcvp+865SCk/UBC1KjFbgnRDOM5yF",
            "DAFIIh3Qlg3MwajY5iq+VDFHblDcZXCocbmQFk1Q138tpPYYDN5srXYpzBp+r4TH",
            "qDyL9iihactCn4I0wgSDWCSZpYMpbXO/6CwqubPwIBoHZneKbqdwgm/z4KvSnjN3",
            "fXUip0aR2hncJ6Sq2Miz+eY/EkjqQG7InzYNBwIDAQABAoIBABf0x7niVyqn/spT",
            "q3XbuUZJtL72bOCUaYKXHXVAHsHtXzzUBhrlmxANvOC7DZwcQM4sRhCM4nxBqLDo",
            "00BDZ9GukyHaKsaPY4VitccIZn25TKdKtFBHq4J0qtszQnDqLT3IVOy9u3FTMnFf",
            "ILhX/5oGgvcdhlmHgMIgMZ7cmA4yYwz7oa0ogXjtbFYp/edh5kEqcai7pNt8h/M4",
            "ZmOu0bnwf5ucHxtK5WvkywZzh63bru3M0+XNuJ2tkLb96zvTkqcAqylX3cQu6g3O",
            "ztClFMcZJoxOD5S4qIpzJ72P4ahwMklS3xKnUQngC2LQksP/ubznaEI+dYTBlyLh",
            "2sQ7KsECgYEA6wz35Qo9S4nbezstJT+GR7MVWRccF4MPPQElwbSAnP/dJnx7XuCX",
            "gQ+62ark0ZPnFINkc9MtXxZD1xO+BgFbZBHnFhCPQFPVioAhWOqp64OA/H3ZRsOn",
            "7yIgPLqzUq2bzvarq9ygtQc4LbDxUcajtzbv3BaqAtIpeRY22YLc7w8CgYEAwHmO",
            "L/K37Gqlie1Pa6WkTn0thPWyedPu4TbeZF+1gjkRfVeQlM50eCITH2wwzska9Mqe",
            "1ncSrcGhwN5VGNX5Nve2jLBFRDl0CjdpUl+3V6RzViReJd9RPdiU+IOghyQGXnAr",
            "sERR1/qfPbIXqqLc0v6Z4EEYvbbBKOGS8dEkAokCgYAh7qRWz0yb/BHQT3Gr/+it",
            "rx+01c47YrMvdlvyA9HRWGqfpLbWsouMmS27QJ151+UzI+i7g8/3+yneAb6b9VQx",
            "NRhsKgXUHoYkUWz+/hl7o2dai/xy58n1jrKisb0zgVaN4TRVQit9Fsa4aePcj1WR",
            "HIAyAJ+Yeqh8D4XpjqfAZwKBgQCR55NxpXznKrDyLYLXB2nWVe37rITu9UlQUFel",
            "nyfo33nymj5vj1Ga/7mfSFR3bNuSVUazLPBr5yzHF8NKYGna0U0AuV7IqQTd+cNN",
            "PmGtfmwwEMGN1Aux5kyHVsCJsTViwYVcyW2BW+r6ydZG886R446iALbQmYkzhEvw",
            "I6o4gQKBgH6mGwLYH0ri8WNrOwlGp1yZKR1Yh49nDcWbgB3vWeqHgpnqm0d2Tme9",
            "gHMD4cnG+pdSSXpZHVLyuy2tIzPbtzotLfnB739WS+IH/kJvw/3sMSYtsA40q05t",
            "0XeOVQY63S8dsNCZuRLu5H6f1AquwhM+Ht62I2QyPsaLvSQVFPK4",
        );

        let token_mints = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let token_mints_handler = std::sync::Arc::clone(&token_mints);
        let app = axum::Router::new().fallback(
            move |method: http::Method,
                  uri: http::Uri,
                  headers: http::HeaderMap,
                  body: bytes::Bytes| {
                let mints = std::sync::Arc::clone(&token_mints_handler);
                async move {
                    use axum::response::IntoResponse as _;

                    if method == http::Method::POST
                        && uri.path() == "/app/installations/777/access_tokens"
                    {
                        let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
                        assert_eq!(
                            payload,
                            serde_json::json!({
                                "repositories": ["elo"],
                                "permissions": { "contents": "read" }
                            })
                        );
                        let n = mints.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        return (
                            http::StatusCode::CREATED,
                            axum::Json(serde_json::json!({ "token": format!("ghs_contents_{n}") })),
                        )
                            .into_response();
                    }
                    if method == http::Method::GET
                        && uri.path() == "/repos/lorenzolfm/elo/contents/garimpo.toml"
                    {
                        let accept =
                            headers.get(http::header::ACCEPT).and_then(|value| value.to_str().ok());
                        assert_eq!(accept, Some(crate::github::client::GITHUB_RAW_ACCEPT));
                        match uri.query() {
                            Some("ref=main") => {
                                return (http::StatusCode::OK, "slug = \"elo\"\n").into_response();
                            },
                            Some("ref=missing") => {
                                return (
                                    http::StatusCode::NOT_FOUND,
                                    axum::Json(serde_json::json!({ "message": "Not Found" })),
                                )
                                    .into_response();
                            },
                            Some("ref=oversized") => {
                                return (http::StatusCode::OK, "x".repeat(64)).into_response();
                            },
                            Some("ref=partial") => {
                                return (http::StatusCode::PARTIAL_CONTENT, "slug = \"elo\"\n")
                                    .into_response();
                            },
                            _ => {},
                        }
                    }
                    (http::StatusCode::NOT_FOUND, "not found").into_response()
                }
            },
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            drop(axum::serve(listener, app).await);
        });

        let pem = format!(
            "-----BEGIN RSA PRIVATE KEY-----\n{TEST_PKCS1_BODY}\n-----END RSA PRIVATE KEY-----\n"
        );
        let client = crate::github::client::Client::new(
            database::types::PositiveBigint::try_from(123_456).unwrap(),
            crate::github::jwt::AppPrivateKey::from_pem(&pem).unwrap(),
            format!("http://127.0.0.1:{}", addr.port()).parse().unwrap(),
            "https://garimpo.example.test".parse().unwrap(),
            None,
        )
        .unwrap();
        let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
        let repo = database::types::GithubRepoName::try_from("elo").unwrap();
        let inst = database::types::PositiveBigint::try_from(777).unwrap();

        let found = client
            .fetch_repo_file(&owner, &repo, Some(inst), "garimpo.toml", "main", 32)
            .await
            .unwrap();
        assert_eq!(
            found.file,
            crate::github::client::RepoFileLookup::Found("slug = \"elo\"\n".to_owned())
        );
        assert_eq!(found.refreshed_installation_id, None);

        let missing = client
            .fetch_repo_file(&owner, &repo, Some(inst), "garimpo.toml", "missing", 32)
            .await
            .unwrap();
        assert_eq!(missing.file, crate::github::client::RepoFileLookup::NotFound);
        assert_eq!(token_mints.load(std::sync::atomic::Ordering::SeqCst), 1);

        let oversized = client
            .fetch_repo_file(&owner, &repo, Some(inst), "garimpo.toml", "oversized", 32)
            .await;
        assert!(matches!(
            oversized,
            Err(crate::github::client::GithubError::ResponseTooLarge {
                bytes: Some(64),
                max_bytes: 32,
            })
        ));

        let partial =
            client.fetch_repo_file(&owner, &repo, Some(inst), "garimpo.toml", "partial", 32).await;
        assert!(matches!(
            partial,
            Err(crate::github::client::GithubError::HttpStatus { status: 206, .. })
        ));

        let bad_path =
            client.fetch_repo_file(&owner, &repo, Some(inst), "../secret", "main", 32).await;
        assert!(matches!(bad_path, Err(crate::github::client::GithubError::InvalidResponse(_))));

        client.evict_all_cached_tokens(inst).await;
        let refetched = client
            .fetch_repo_file(&owner, &repo, Some(inst), "garimpo.toml", "main", 32)
            .await
            .unwrap();
        assert_eq!(
            refetched.file,
            crate::github::client::RepoFileLookup::Found("slug = \"elo\"\n".to_owned())
        );
        assert_eq!(token_mints.load(std::sync::atomic::Ordering::SeqCst), 2);
        server.abort();
    }

    #[test]
    fn check_run_output_omits_annotations_when_none_and_serializes_when_some() {
        let without = crate::github::client::CheckRunOutput {
            title: "Build".to_owned(),
            summary: "Passed".to_owned(),
            text: None,
            annotations: None,
        };
        let without_json = serde_json::to_value(&without).unwrap();
        assert!(without_json.get("annotations").is_none());
        assert!(without_json.get("text").is_none());

        let with = crate::github::client::CheckRunOutput {
            title: "Build".to_owned(),
            summary: "Failed".to_owned(),
            text: Some("log tail".to_owned()),
            annotations: Some(vec![
                crate::github::client::CheckRunAnnotation {
                    path: "src/lib.rs".to_owned(),
                    start_line: 10,
                    end_line: 10,
                    start_column: Some(4),
                    end_column: Some(12),
                    annotation_level: crate::github::client::CheckRunAnnotationLevel::Failure,
                    message: "mismatched types".to_owned(),
                    title: Some("E0308".to_owned()),
                },
                crate::github::client::CheckRunAnnotation {
                    path: "README.md".to_owned(),
                    start_line: 1,
                    end_line: 2,
                    start_column: None,
                    end_column: None,
                    annotation_level: crate::github::client::CheckRunAnnotationLevel::Notice,
                    message: "info".to_owned(),
                    title: None,
                },
            ]),
        };
        let with_json = serde_json::to_value(&with).unwrap();
        let annotations = with_json["annotations"].as_array().unwrap();
        assert_eq!(annotations.len(), 2);
        assert_eq!(
            annotations[0],
            serde_json::json!({
                "path": "src/lib.rs",
                "start_line": 10,
                "end_line": 10,
                "start_column": 4,
                "end_column": 12,
                "annotation_level": "failure",
                "message": "mismatched types",
                "title": "E0308",
            })
        );
        assert_eq!(
            annotations[1],
            serde_json::json!({
                "path": "README.md",
                "start_line": 1,
                "end_line": 2,
                "annotation_level": "notice",
                "message": "info",
            })
        );
    }

    #[tokio::test]
    async fn fetch_pull_request_parses_open_closed_fork_and_not_found() {
        const TEST_PKCS1_BODY: &str = concat!(
            "MIIEowIBAAKCAQEAsLlVmiqtgAiSOIzJwUXwnNgXTW7g9ylwlWY9cif/Iws20EJ5",
            "6uYBxto4b1eq6VjHeb/OHVyk3Aq/LkOqC3zVJ0IvRTIK2xAU4o6OhAoSY1nb0wdd",
            "kIox2uPp3Zji9WnfuZ6Qr7zsCEKAEvLOE2KMcvp+865SCk/UBC1KjFbgnRDOM5yF",
            "DAFIIh3Qlg3MwajY5iq+VDFHblDcZXCocbmQFk1Q138tpPYYDN5srXYpzBp+r4TH",
            "qDyL9iihactCn4I0wgSDWCSZpYMpbXO/6CwqubPwIBoHZneKbqdwgm/z4KvSnjN3",
            "fXUip0aR2hncJ6Sq2Miz+eY/EkjqQG7InzYNBwIDAQABAoIBABf0x7niVyqn/spT",
            "q3XbuUZJtL72bOCUaYKXHXVAHsHtXzzUBhrlmxANvOC7DZwcQM4sRhCM4nxBqLDo",
            "00BDZ9GukyHaKsaPY4VitccIZn25TKdKtFBHq4J0qtszQnDqLT3IVOy9u3FTMnFf",
            "ILhX/5oGgvcdhlmHgMIgMZ7cmA4yYwz7oa0ogXjtbFYp/edh5kEqcai7pNt8h/M4",
            "ZmOu0bnwf5ucHxtK5WvkywZzh63bru3M0+XNuJ2tkLb96zvTkqcAqylX3cQu6g3O",
            "ztClFMcZJoxOD5S4qIpzJ72P4ahwMklS3xKnUQngC2LQksP/ubznaEI+dYTBlyLh",
            "2sQ7KsECgYEA6wz35Qo9S4nbezstJT+GR7MVWRccF4MPPQElwbSAnP/dJnx7XuCX",
            "gQ+62ark0ZPnFINkc9MtXxZD1xO+BgFbZBHnFhCPQFPVioAhWOqp64OA/H3ZRsOn",
            "7yIgPLqzUq2bzvarq9ygtQc4LbDxUcajtzbv3BaqAtIpeRY22YLc7w8CgYEAwHmO",
            "L/K37Gqlie1Pa6WkTn0thPWyedPu4TbeZF+1gjkRfVeQlM50eCITH2wwzska9Mqe",
            "1ncSrcGhwN5VGNX5Nve2jLBFRDl0CjdpUl+3V6RzViReJd9RPdiU+IOghyQGXnAr",
            "sERR1/qfPbIXqqLc0v6Z4EEYvbbBKOGS8dEkAokCgYAh7qRWz0yb/BHQT3Gr/+it",
            "rx+01c47YrMvdlvyA9HRWGqfpLbWsouMmS27QJ151+UzI+i7g8/3+yneAb6b9VQx",
            "NRhsKgXUHoYkUWz+/hl7o2dai/xy58n1jrKisb0zgVaN4TRVQit9Fsa4aePcj1WR",
            "HIAyAJ+Yeqh8D4XpjqfAZwKBgQCR55NxpXznKrDyLYLXB2nWVe37rITu9UlQUFel",
            "nyfo33nymj5vj1Ga/7mfSFR3bNuSVUazLPBr5yzHF8NKYGna0U0AuV7IqQTd+cNN",
            "PmGtfmwwEMGN1Aux5kyHVsCJsTViwYVcyW2BW+r6ydZG886R446iALbQmYkzhEvw",
            "I6o4gQKBgH6mGwLYH0ri8WNrOwlGp1yZKR1Yh49nDcWbgB3vWeqHgpnqm0d2Tme9",
            "gHMD4cnG+pdSSXpZHVLyuy2tIzPbtzotLfnB739WS+IH/kJvw/3sMSYtsA40q05t",
            "0XeOVQY63S8dsNCZuRLu5H6f1AquwhM+Ht62I2QyPsaLvSQVFPK4",
        );

        let token_mints = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let token_mints_clone = std::sync::Arc::clone(&token_mints);
        let head_sha = "1111111111111111111111111111111111111111";
        let base_sha = "2222222222222222222222222222222222222222";
        let app = axum::Router::new().fallback(
            move |method: http::Method, uri: http::Uri, body: bytes::Bytes| {
                let token_mints = std::sync::Arc::clone(&token_mints_clone);
                async move {
                    use axum::response::IntoResponse as _;

                    if method == http::Method::POST
                        && uri.path() == "/app/installations/777/access_tokens"
                    {
                        let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
                        assert_eq!(payload["permissions"]["pull_requests"], "read");
                        assert_eq!(payload["repositories"], serde_json::json!(["elo"]));
                        token_mints.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        return (
                            http::StatusCode::CREATED,
                            axum::Json(serde_json::json!({ "token": "ghs_pr_token" })),
                        )
                            .into_response();
                    }
                    if method == http::Method::GET && uri.path() == "/repos/lorenzolfm/elo/pulls/12"
                    {
                        return (
                            http::StatusCode::OK,
                            axum::Json(serde_json::json!({
                                "number": 12,
                                "state": "open",
                                "merged": false,
                                "draft": true,
                                "user": { "login": "lorenzolfm" },
                                "head": { "sha": head_sha, "repo": { "id": 100 } },
                                "base": { "sha": base_sha, "repo": { "id": 100 } }
                            })),
                        )
                            .into_response();
                    }
                    if method == http::Method::GET && uri.path() == "/repos/lorenzolfm/elo/pulls/13"
                    {
                        return (
                            http::StatusCode::OK,
                            axum::Json(serde_json::json!({
                                "number": 13,
                                "state": "closed",
                                "merged": true,
                                "draft": false,
                                "user": { "login": "contributor" },
                                "head": { "sha": head_sha, "repo": { "id": 999 } },
                                "base": { "sha": base_sha, "repo": { "id": 100 } }
                            })),
                        )
                            .into_response();
                    }
                    if method == http::Method::GET
                        && uri.path() == "/repos/lorenzolfm/elo/pulls/404"
                    {
                        return (
                            http::StatusCode::NOT_FOUND,
                            axum::Json(serde_json::json!({ "message": "Not Found" })),
                        )
                            .into_response();
                    }
                    if method == http::Method::GET
                        && uri.path() == "/repos/lorenzolfm/elo/pulls/500"
                    {
                        return (
                            http::StatusCode::INTERNAL_SERVER_ERROR,
                            axum::Json(serde_json::json!({ "message": "boom" })),
                        )
                            .into_response();
                    }
                    (http::StatusCode::NOT_FOUND, "not found").into_response()
                }
            },
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            drop(axum::serve(listener, app).await);
        });
        let pem = format!(
            "-----BEGIN RSA PRIVATE KEY-----\n{TEST_PKCS1_BODY}\n-----END RSA PRIVATE KEY-----\n"
        );
        let client = crate::github::client::Client::new(
            database::types::PositiveBigint::try_from(123_456).unwrap(),
            crate::github::jwt::AppPrivateKey::from_pem(&pem).unwrap(),
            format!("http://127.0.0.1:{}", addr.port()).parse().unwrap(),
            "https://garimpo.example.test".parse().unwrap(),
            None,
        )
        .unwrap();
        let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
        let repo = database::types::GithubRepoName::try_from("elo").unwrap();
        let inst = database::types::PositiveBigint::try_from(777).unwrap();

        let open = client
            .fetch_pull_request(
                &owner,
                &repo,
                Some(inst),
                database::types::PositiveInteger::try_from(12).unwrap(),
            )
            .await
            .unwrap();
        let crate::github::client::PullRequestLookup::Found(open_pr) = open.pull_request else {
            panic!("expected open PR");
        };
        assert_eq!(open_pr.state, crate::github::client::PullRequestState::Open);
        assert!(!open_pr.merged);
        assert!(open_pr.draft);
        assert_eq!(open_pr.head_sha.as_str(), head_sha);
        assert_eq!(open_pr.base_sha.as_str(), base_sha);
        assert_eq!(open_pr.head_repo_id, Some(open_pr.base_repo_id));
        assert_eq!(
            open_pr.author_login.as_ref().map(database::types::GithubActor::as_str),
            Some("lorenzolfm")
        );

        let closed = client
            .fetch_pull_request(
                &owner,
                &repo,
                Some(inst),
                database::types::PositiveInteger::try_from(13).unwrap(),
            )
            .await
            .unwrap();
        let crate::github::client::PullRequestLookup::Found(closed_pr) = closed.pull_request else {
            panic!("expected closed PR");
        };
        assert_eq!(closed_pr.state, crate::github::client::PullRequestState::Closed);
        assert!(closed_pr.merged);
        assert_ne!(closed_pr.head_repo_id, Some(closed_pr.base_repo_id));

        let missing = client
            .fetch_pull_request(
                &owner,
                &repo,
                Some(inst),
                database::types::PositiveInteger::try_from(404).unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.pull_request, crate::github::client::PullRequestLookup::NotFound);

        let transient = client
            .fetch_pull_request(
                &owner,
                &repo,
                Some(inst),
                database::types::PositiveInteger::try_from(500).unwrap(),
            )
            .await;
        assert!(matches!(
            transient,
            Err(crate::github::client::GithubError::HttpStatus { status: 500, .. })
        ));
        assert_eq!(token_mints.load(std::sync::atomic::Ordering::SeqCst), 1);
        server.abort();
    }

    #[tokio::test]
    async fn list_pull_requests_page_mints_pull_requests_read_token_and_parses_states() {
        let token_bodies =
            std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<serde_json::Value>::new()));
        let paths = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
        let app = axum::Router::new()
            .route(
                "/app/installations/{id}/access_tokens",
                axum::routing::post({
                    let token_bodies = std::sync::Arc::clone(&token_bodies);
                    move |axum::Json(body): axum::Json<serde_json::Value>| {
                        let token_bodies = std::sync::Arc::clone(&token_bodies);
                        async move {
                            let mut guard = token_bodies.lock().await;
                            guard.push(body);
                            let idx = guard.len();
                            (
                                http::StatusCode::CREATED,
                                axum::Json(serde_json::json!({
                                    "token": format!("ghs_pr_token_{idx}")
                                })),
                            )
                        }
                    }
                }),
            )
            .route(
                "/repos/lorenzolfm/palheiro/pulls",
                axum::routing::get({
                    let paths = std::sync::Arc::clone(&paths);
                    move |uri: http::Uri, headers: http::HeaderMap| {
                        let paths = std::sync::Arc::clone(&paths);
                        async move {
                            assert_eq!(
                                headers
                                    .get(http::header::AUTHORIZATION)
                                    .and_then(|v| v.to_str().ok()),
                                Some("Bearer ghs_pr_token_1")
                            );
                            let path_and_query =
                                uri.path_and_query().map_or_else(String::new, ToString::to_string);
                            let is_page_one = path_and_query.ends_with("&page=1");
                            paths.lock().await.push(path_and_query);
                            if is_page_one {
                                let body = serde_json::json!([
                                    {
                                        "number": 10,
                                        "state": "open",
                                        "merged_at": null,
                                        "updated_at": "2026-12-21T07:18:00Z",
                                        "user": { "login": "example-bot[bot]" }
                                    },
                                    {
                                        "number": 9,
                                        "state": "closed",
                                        "merged_at": "2026-12-21T06:00:00Z",
                                        "updated_at": "2026-12-21T06:00:00Z",
                                        "user": { "login": "lorenzolfm" }
                                    }
                                ]);
                                let mut response_headers = http::HeaderMap::new();
                                response_headers.insert(
                                    http::header::LINK,
                                    http::HeaderValue::from_static(
                                        "<https://api.github.com/repos/lorenzolfm/palheiro/pulls?\
                                         page=2>; rel=\"next\"",
                                    ),
                                );
                                (http::StatusCode::OK, response_headers, axum::Json(body))
                            } else {
                                let body = serde_json::json!([
                                    {
                                        "number": 8,
                                        "state": "closed",
                                        "merged_at": null,
                                        "updated_at": "2026-12-20T12:00:00Z",
                                        "user": null
                                    }
                                ]);
                                let mut response_headers = http::HeaderMap::new();
                                response_headers.insert(
                                    http::header::LINK,
                                    http::HeaderValue::from_static(
                                        "<https://api.github.com/repos/lorenzolfm/palheiro/pulls?\
                                         page=1>; rel=\"prev\"",
                                    ),
                                );
                                (http::StatusCode::OK, response_headers, axum::Json(body))
                            }
                        }
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            drop(axum::serve(listener, app).await);
        });

        let key = crate::github::jwt::tests::test_private_key();
        let api_base: crate::github::client::ApiBaseUrl =
            format!("http://127.0.0.1:{}", addr.port()).parse().unwrap();
        let details_base: crate::github::client::DetailsBaseUrl =
            "https://garimpo.example.test".parse().unwrap();
        let client = crate::github::client::Client::new(
            database::types::PositiveBigint::try_from(123_456).unwrap(),
            key,
            api_base,
            details_base,
            None,
        )
        .unwrap();
        let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
        let repo = database::types::GithubRepoName::try_from("palheiro").unwrap();
        let installation_id = Some(database::types::PositiveBigint::try_from(777).unwrap());

        let page1 = client
            .list_pull_requests_page(
                &owner,
                &repo,
                installation_id,
                std::num::NonZeroU16::new(1).unwrap(),
            )
            .await
            .unwrap();
        assert!(page1.has_next);
        assert_eq!(page1.pull_requests.len(), 2);
        assert_eq!(*page1.pull_requests[0].number, 10);
        assert_eq!(page1.pull_requests[0].author.as_str(), "example-bot[bot]");
        assert_eq!(page1.pull_requests[0].state, database::types::PullRequestState::Open);
        assert_eq!(*page1.pull_requests[1].number, 9);
        assert_eq!(page1.pull_requests[1].author.as_str(), "lorenzolfm");
        assert_eq!(page1.pull_requests[1].state, database::types::PullRequestState::Merged);

        let page2 = client
            .list_pull_requests_page(
                &owner,
                &repo,
                installation_id,
                std::num::NonZeroU16::new(2).unwrap(),
            )
            .await
            .unwrap();
        assert!(!page2.has_next);
        assert_eq!(page2.pull_requests.len(), 1);
        assert_eq!(*page2.pull_requests[0].number, 8);
        assert_eq!(page2.pull_requests[0].author.as_str(), "ghost");
        assert_eq!(page2.pull_requests[0].state, database::types::PullRequestState::Closed);

        let minted = token_bodies.lock().await;
        assert_eq!(minted.len(), 1);
        assert_eq!(
            minted[0],
            serde_json::json!({
                "repositories": ["palheiro"],
                "permissions": { "pull_requests": "read" }
            })
        );
        let seen_paths = paths.lock().await;
        assert_eq!(
            seen_paths.as_slice(),
            &[
                "/repos/lorenzolfm/palheiro/pulls?state=all&sort=updated&direction=desc&\
                 per_page=100&page=1",
                "/repos/lorenzolfm/palheiro/pulls?state=all&sort=updated&direction=desc&\
                 per_page=100&page=2",
            ]
        );
        drop(minted);
        drop(seen_paths);
        server.abort();
    }

    #[test]
    fn parse_pull_request_summary_rejects_missing_user_and_contradictory_merge_state() {
        let missing_user: crate::github::client::PullRequestSummaryResponse =
            serde_json::from_value(serde_json::json!({
                "number": 1,
                "state": "open",
                "merged_at": null,
                "updated_at": "2026-12-21T07:18:00Z"
            }))
            .unwrap();
        let error = crate::github::client::parse_pull_request_summary(&missing_user).unwrap_err();
        assert!(error.to_string().contains("missing user field"), "{error}");

        let open_with_merged_at: crate::github::client::PullRequestSummaryResponse =
            serde_json::from_value(serde_json::json!({
                "number": 2,
                "state": "open",
                "merged_at": "2026-12-21T07:18:00Z",
                "updated_at": "2026-12-21T07:18:00Z",
                "user": { "login": "lorenzolfm" }
            }))
            .unwrap();
        let error =
            crate::github::client::parse_pull_request_summary(&open_with_merged_at).unwrap_err();
        assert!(error.to_string().contains("open with merged_at set"), "{error}");

        let bad_merged_at: crate::github::client::PullRequestSummaryResponse =
            serde_json::from_value(serde_json::json!({
                "number": 3,
                "state": "closed",
                "merged_at": "not-a-timestamp",
                "updated_at": "2026-12-21T07:18:00Z",
                "user": { "login": "lorenzolfm" }
            }))
            .unwrap();
        let error = crate::github::client::parse_pull_request_summary(&bad_merged_at).unwrap_err();
        assert!(error.to_string().contains("invalid merged_at"), "{error}");
    }

    #[tokio::test]
    async fn mint_clone_token_caches_repo_token_and_invalidates_on_auth_failure() {
        let token_bodies =
            std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<serde_json::Value>::new()));
        let fail_status = std::sync::Arc::new(std::sync::atomic::AtomicU16::new(0));
        let app = axum::Router::new().route(
            "/app/installations/{id}/access_tokens",
            axum::routing::post({
                let token_bodies = std::sync::Arc::clone(&token_bodies);
                let fail_status = std::sync::Arc::clone(&fail_status);
                move |axum::Json(body): axum::Json<serde_json::Value>| {
                    let token_bodies = std::sync::Arc::clone(&token_bodies);
                    let fail_status = std::sync::Arc::clone(&fail_status);
                    async move {
                        let status_code = fail_status.swap(0, std::sync::atomic::Ordering::SeqCst);
                        if status_code != 0 {
                            let status = http::StatusCode::from_u16(status_code).unwrap();
                            return (
                                status,
                                axum::Json(serde_json::json!({ "message": "rejected" })),
                            );
                        }
                        let mut guard = token_bodies.lock().await;
                        guard.push(body);
                        let idx = guard.len();
                        (
                            http::StatusCode::CREATED,
                            axum::Json(serde_json::json!({
                                "token": format!("ghs_clone_token_{idx}")
                            })),
                        )
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            drop(axum::serve(listener, app).await);
        });

        let key = crate::github::jwt::tests::test_private_key();
        let api_base: crate::github::client::ApiBaseUrl =
            format!("http://127.0.0.1:{}", addr.port()).parse().unwrap();
        let details_base: crate::github::client::DetailsBaseUrl =
            "https://garimpo.example.test".parse().unwrap();
        let client = crate::github::client::Client::new(
            database::types::PositiveBigint::try_from(123_456).unwrap(),
            key,
            api_base,
            details_base,
            None,
        )
        .unwrap();
        let installation_id = database::types::PositiveBigint::try_from(777).unwrap();
        let repo = database::types::GithubRepoName::try_from("garimpo").unwrap();

        let first = client.mint_clone_token(installation_id, &repo).await.unwrap();
        let second = client.mint_clone_token(installation_id, &repo).await.unwrap();
        assert_eq!(first.as_str(), "ghs_clone_token_1");
        assert_eq!(second.as_str(), "ghs_clone_token_1");
        assert_eq!(token_bodies.lock().await.len(), 1);
        assert_eq!(
            token_bodies.lock().await[0],
            serde_json::json!({
                "repositories": ["garimpo"],
                "permissions": { "contents": "read" }
            })
        );

        client.evict_all_cached_tokens(installation_id).await;
        fail_status.store(404, std::sync::atomic::Ordering::SeqCst);
        let err = client.mint_clone_token(installation_id, &repo).await.unwrap_err();
        assert!(matches!(err, crate::github::client::GithubError::HttpStatus { status: 404, .. }));

        let third = client.mint_clone_token(installation_id, &repo).await.unwrap();
        assert_eq!(third.as_str(), "ghs_clone_token_2");
        assert_eq!(token_bodies.lock().await.len(), 2);
        server.abort();
    }

    #[tokio::test]
    async fn http_transport_enforces_connect_timeout_and_gives_stale_retries_fresh_budget() {
        use tokio::io::AsyncReadExt as _;
        use tokio::io::AsyncWriteExt as _;

        assert!(
            crate::github::client::IDLE_CONNECTION_TTL < std::time::Duration::from_secs(60),
            "idle connection TTL should be shorter than 60s"
        );
        assert!(
            crate::github::client::CONNECT_TIMEOUT < crate::github::client::REQUEST_TIMEOUT,
            "connect timeout should be shorter than request timeout"
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let accepts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let accepts_server = std::sync::Arc::clone(&accepts);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let count = accepts_server.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                tokio::spawn(async move {
                    let mut buf = [0_u8; 4096];
                    if count == 1 {
                        let Ok(read) = stream.read(&mut buf).await else {
                            return;
                        };
                        if read == 0 {
                            return;
                        }
                        let reply = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\
                                     connection: keep-alive\r\n\r\nok";
                        if stream.write_all(reply.as_bytes()).await.is_err() {
                            return;
                        }
                        if stream.read(&mut buf).await.unwrap_or(0) > 0 {
                            tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                        }
                        return;
                    }
                    if stream.read(&mut buf).await.unwrap_or(0) > 0 {
                        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                        let reply = "HTTP/1.1 200 OK\r\ncontent-length: 7\r\n\
                                     connection: close\r\n\r\nretried";
                        drop(stream.write_all(reply.as_bytes()).await);
                    }
                });
            }
        });

        let base_url: crate::github::client::ApiBaseUrl =
            format!("http://127.0.0.1:{}", addr.port()).parse().unwrap();
        let transport = crate::github::client::HttpTransport::new(
            base_url,
            None,
            std::time::Duration::from_millis(1300),
            4096,
        )
        .unwrap();

        let make_request = || crate::github::client::TransportRequest {
            method: http::Method::GET,
            path_and_query: "/ping",
            auth_header: None,
            accept: "application/json",
            user_agent: "garimpo-test",
            extra_headers: &[],
            json_body: None,
        };
        let (status1, body1) = transport.send(make_request()).await.unwrap();
        assert_eq!(status1, http::StatusCode::OK);
        assert_eq!(body1.as_ref(), b"ok");

        let (status2, body2) = transport.send(make_request()).await.unwrap();
        assert_eq!(status2, http::StatusCode::OK);
        assert_eq!(body2.as_ref(), b"retried");
        assert_eq!(accepts.load(std::sync::atomic::Ordering::SeqCst), 2);
        server.abort();

        let stall_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stall_addr = stall_listener.local_addr().unwrap();
        let stall_server = tokio::spawn(async move {
            let Ok((_stream, _)) = stall_listener.accept().await else {
                return;
            };
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        });

        let ca_path = std::env::temp_dir()
            .join(format!("garimpo-connect-timeout-test-{}.pem", std::process::id()));
        std::fs::write(&ca_path, TEST_CA_PEM).unwrap();
        let tls_base: crate::github::client::ApiBaseUrl =
            format!("https://127.0.0.1:{}", stall_addr.port()).parse().unwrap();
        let connect_timeout = std::time::Duration::from_millis(100);
        let tls_transport = crate::github::client::HttpTransport::new(
            tls_base,
            Some(&ca_path),
            std::time::Duration::from_secs(3),
            4096,
        )
        .unwrap()
        .with_connect_timeout(connect_timeout);
        std::fs::remove_file(&ca_path).unwrap();

        let started = tokio::time::Instant::now();
        let err = tls_transport.send(make_request()).await.unwrap_err();
        let elapsed = started.elapsed();
        assert!(
            matches!(
                err,
                crate::github::client::TransportError::Timeout { after }
                    if after == connect_timeout
            ),
            "{err:?}"
        );
        assert!(
            elapsed < std::time::Duration::from_millis(1500),
            "connect timeout took too long: {elapsed:?}"
        );
        stall_server.abort();
    }

    #[tokio::test]
    async fn list_commit_check_runs_encodes_check_name_and_parses_external_ids() {
        let seen_paths = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
        let app = axum::Router::new()
            .route(
                "/app/installations/{id}/access_tokens",
                axum::routing::post(|| async {
                    (
                        http::StatusCode::CREATED,
                        axum::Json(serde_json::json!({ "token": "ghs_checks_token" })),
                    )
                }),
            )
            .route(
                "/repos/lorenzolfm/garimpo/commits/{sha}/check-runs",
                axum::routing::get({
                    let seen_paths = std::sync::Arc::clone(&seen_paths);
                    move |uri: http::Uri, headers: http::HeaderMap| {
                        let seen_paths = std::sync::Arc::clone(&seen_paths);
                        async move {
                            assert_eq!(
                                headers
                                    .get(http::header::AUTHORIZATION)
                                    .and_then(|v| v.to_str().ok()),
                                Some("Bearer ghs_checks_token")
                            );
                            seen_paths.lock().await.push(
                                uri.path_and_query().map_or_else(String::new, ToString::to_string),
                            );
                            (
                                http::StatusCode::OK,
                                axum::Json(serde_json::json!({
                                    "total_count": 3,
                                    "check_runs": [
                                        {
                                            "id": 9001,
                                            "external_id": "ci-job:10",
                                            "app": { "id": 123_456 }
                                        },
                                        {
                                            "id": 9002,
                                            "external_id": null
                                        },
                                        {
                                            "id": 9003,
                                            "external_id": "ci-job:10",
                                            "app": { "id": 999_999 }
                                        }
                                    ]
                                })),
                            )
                        }
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            drop(axum::serve(listener, app).await);
        });

        let key = crate::github::jwt::tests::test_private_key();
        let api_base: crate::github::client::ApiBaseUrl =
            format!("http://127.0.0.1:{}", addr.port()).parse().unwrap();
        let details_base: crate::github::client::DetailsBaseUrl =
            "https://garimpo.example.test".parse().unwrap();
        let client = crate::github::client::Client::new(
            database::types::PositiveBigint::try_from(123_456).unwrap(),
            key,
            api_base,
            details_base,
            None,
        )
        .unwrap();
        let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
        let repo = database::types::GithubRepoName::try_from("garimpo").unwrap();
        let head_sha = database::types::Commit::try_from("a".repeat(40)).unwrap();
        let installation_id = Some(database::types::PositiveBigint::try_from(777).unwrap());

        let listed = client
            .list_commit_check_runs(installation_id, &owner, &repo, &head_sha, "garimpo / nix-eval")
            .await
            .unwrap();
        assert_eq!(listed.refreshed_installation_id, None);
        assert_eq!(listed.check_runs.len(), 2);
        assert_eq!(*listed.check_runs[0].id, 9001);
        assert_eq!(listed.check_runs[0].external_id.as_deref(), Some("ci-job:10"));
        assert_eq!(*listed.check_runs[1].id, 9002);
        assert_eq!(listed.check_runs[1].external_id, None);

        let paths = seen_paths.lock().await;
        assert_eq!(
            paths.as_slice(),
            &[format!(
                "/repos/lorenzolfm/garimpo/commits/{}/check-runs?\
                 check_name=garimpo%20%2F%20nix-eval&app_id=123456&filter=all&per_page=100",
                "a".repeat(40)
            )]
        );
        drop(paths);
        server.abort();
    }

    #[tokio::test]
    async fn connect_tcp_falls_through_after_failing_address_and_with_timeout_scales_connect() {
        let closed_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_addr = closed_listener.local_addr().unwrap();
        drop(closed_listener);

        let open_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open_addr = open_listener.local_addr().unwrap();
        let accept = tokio::spawn(async move { open_listener.accept().await });

        let stream = crate::github::client::connect_tcp(&[closed_addr, open_addr]).await.unwrap();
        assert_eq!(stream.peer_addr().unwrap(), open_addr);
        drop(stream);
        accept.await.unwrap().unwrap();

        let base_url: crate::github::client::ApiBaseUrl =
            format!("http://127.0.0.1:{}", open_addr.port()).parse().unwrap();
        let short = crate::github::client::HttpTransport::new(
            base_url,
            None,
            std::time::Duration::from_millis(200),
            4096,
        )
        .unwrap();
        assert_eq!(short.connect_timeout, std::time::Duration::from_millis(200));
        let extended = short.with_timeout(std::time::Duration::from_secs(10));
        assert_eq!(extended.connect_timeout, crate::github::client::CONNECT_TIMEOUT);
        assert_eq!(extended.request_timeout, std::time::Duration::from_secs(10));
    }
}
