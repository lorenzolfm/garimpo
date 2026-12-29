use base64::Engine as _;
use http_body_util::BodyExt as _;
use rustls_pki_types::pem::PemObject as _;
use std::io::Read as _;

pub const ANTHROPIC_NAME: &str = "anthropic";
pub const OPENAI_NAME: &str = "openai";
pub const ANTHROPIC_API: &str = "https://api.anthropic.com";
pub const OPENAI_API: &str = "https://api.openai.com";
pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const URL_BYTES_MAX: usize = 2_048;

const ANTHROPIC_PATH: &str = "/v1/messages";
const OPENAI_PATH: &str = "/v1/chat/completions";
const MAX_TOKENS: u32 = 8_192;
const API_KEY_FILE_BYTES_MAX: usize = 64 * 1024;
const API_KEY_READS_MAX: usize = API_KEY_FILE_BYTES_MAX + 1_024;
const CA_CERT_PEM_BYTES_MAX: usize = 4 * 1024 * 1024;
const REQUEST_BYTES_MAX: usize = 16 * 1024 * 1024;
const RESPONSE_BYTES_MAX: usize = 16 * 1024 * 1024;
const RESPONSE_FRAMES_MAX: usize = 8_192;
const TOOL_OUTPUT_BYTES_MAX: usize = 512 * 1024;
const TOOL_CALLS_PER_TURN_MAX: usize = 32;
const TURNS_LIMIT_MAX: u32 = 100;
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(3);
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const PAUSE_DEFAULT: std::time::Duration = std::time::Duration::from_mins(15);
const PAUSE_MAX: std::time::Duration = std::time::Duration::from_hours(8 * 24);
const PROVIDER_DOWN_PAUSE: std::time::Duration = std::time::Duration::from_mins(5);
const USER_AGENT: &str = concat!("garimpo-analyst/", env!("CARGO_PKG_VERSION"));
const CA_BUNDLE_CANDIDATES: &[&str] = &[
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/ssl/certs/ca-bundle.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/cert.pem",
];

const _: () = assert!(MAX_TOKENS > 0);
const _: () = assert!(URL_BYTES_MAX > 0);
const _: () = assert!(API_KEY_FILE_BYTES_MAX > 0);
const _: () = assert!(API_KEY_READS_MAX > API_KEY_FILE_BYTES_MAX);
const _: () = assert!(CA_CERT_PEM_BYTES_MAX > 0);
const _: () = assert!(REQUEST_BYTES_MAX > 0);
const _: () = assert!(RESPONSE_BYTES_MAX > 0);
const _: () = assert!(RESPONSE_FRAMES_MAX > 0);
const _: () = assert!(TOOL_OUTPUT_BYTES_MAX > 0);
const _: () = assert!(TOOL_OUTPUT_BYTES_MAX <= RESPONSE_BYTES_MAX);
const _: () = assert!(TOOL_CALLS_PER_TURN_MAX > 0);
const _: () = assert!(TURNS_LIMIT_MAX > 0);
const _: () = assert!(!CONNECT_TIMEOUT.is_zero());
const _: () = assert!(CONNECT_TIMEOUT.as_millis() < REQUEST_TIMEOUT.as_millis());
const _: () = assert!(!PAUSE_DEFAULT.is_zero());
const _: () = assert!(PAUSE_DEFAULT.as_secs() <= PAUSE_MAX.as_secs());
const _: () = assert!(!PROVIDER_DOWN_PAUSE.is_zero());
const _: () = assert!(PROVIDER_DOWN_PAUSE.as_secs() <= PAUSE_MAX.as_secs());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Anthropic,
    OpenAi,
}

impl Provider {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        match raw.trim().to_ascii_lowercase().as_str() {
            ANTHROPIC_NAME => Ok(Self::Anthropic),
            OPENAI_NAME => Ok(Self::OpenAi),
            _ => Err("must be 'anthropic' or 'openai'"),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => ANTHROPIC_NAME,
            Self::OpenAi => OPENAI_NAME,
        }
    }

    #[must_use]
    pub const fn default_api_url(self) -> &'static str {
        match self {
            Self::Anthropic => ANTHROPIC_API,
            Self::OpenAi => OPENAI_API,
        }
    }

    #[must_use]
    pub fn default_endpoint(self) -> Endpoint {
        Endpoint::parse(self.default_api_url())
            .unwrap_or_else(|error| unreachable!("default API URL is valid: {error}"))
    }
}

#[derive(Debug)]
pub enum Error {
    ApiKey { reason: String },
    Url { url: String, reason: &'static str },
    Tls(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ApiKey { reason } => write!(formatter, "API key: {reason}"),
            Self::Url { url, reason } => write!(formatter, "API URL {url:?}: {reason}"),
            Self::Tls(reason) => write!(formatter, "TLS configuration: {reason}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone)]
pub struct ApiKey(std::sync::Arc<zeroize::Zeroizing<String>>);

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ApiKey([REDACTED])")
    }
}

impl ApiKey {
    pub fn read(path: &std::path::Path) -> Result<Self, Error> {
        let mut file = std::fs::File::open(path)
            .map_err(|error| Error::ApiKey { reason: format!("{}: {error}", path.display()) })?;
        let mut bytes = zeroize::Zeroizing::new(vec![0_u8; API_KEY_FILE_BYTES_MAX + 1]);
        let capacity = bytes.capacity();
        let mut len = 0_usize;
        let mut reads = 0_usize;
        while len < bytes.len() {
            if reads >= API_KEY_READS_MAX {
                return Err(Error::ApiKey {
                    reason: format!("{}: exceeded read limit", path.display()),
                });
            }
            reads += 1;
            match file.read(&mut bytes[len..]) {
                Ok(0) => break,
                Ok(read) => len += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {},
                Err(error) => {
                    return Err(Error::ApiKey { reason: format!("{}: {error}", path.display()) });
                },
            }
        }
        assert_eq!(bytes.capacity(), capacity);
        assert!(len <= bytes.len());
        if len > API_KEY_FILE_BYTES_MAX {
            return Err(Error::ApiKey {
                reason: format!("{}: over {API_KEY_FILE_BYTES_MAX} bytes", path.display()),
            });
        }
        let text = std::str::from_utf8(&bytes[..len])
            .map_err(|_| Error::ApiKey { reason: format!("{}: not UTF-8", path.display()) })?;
        Self::new(text.trim())
    }

    pub fn new(value: &str) -> Result<Self, Error> {
        if value.is_empty() {
            return Err(Error::ApiKey { reason: "empty".to_owned() });
        }
        if value.len() > API_KEY_FILE_BYTES_MAX {
            return Err(Error::ApiKey { reason: format!("over {API_KEY_FILE_BYTES_MAX} bytes") });
        }
        if !value.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(Error::ApiKey {
                reason: "holds whitespace, control or non-ASCII characters".to_owned(),
            });
        }
        let bearer = zeroize::Zeroizing::new(format!("Bearer {value}"));
        if http::HeaderValue::from_str(&bearer).is_err()
            || http::HeaderValue::from_str(value).is_err()
        {
            return Err(Error::ApiKey { reason: "is not a valid header value".to_owned() });
        }
        Ok(Self(std::sync::Arc::new(zeroize::Zeroizing::new(value.to_owned()))))
    }

    fn bearer_header(&self) -> (http::HeaderName, http::HeaderValue) {
        let formatted = zeroize::Zeroizing::new(format!("Bearer {}", self.0.as_str()));
        let mut value = http::HeaderValue::from_str(&formatted)
            .unwrap_or_else(|_| unreachable!("ApiKey::new verified the Authorization header"));
        value.set_sensitive(true);
        (http::header::AUTHORIZATION, value)
    }

    fn raw_header(&self, name: http::HeaderName) -> (http::HeaderName, http::HeaderValue) {
        let mut value = http::HeaderValue::from_str(self.0.as_str())
            .unwrap_or_else(|_| unreachable!("ApiKey::new verified the raw header value"));
        value.set_sensitive(true);
        (name, value)
    }
}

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
pub struct Endpoint {
    scheme: Scheme,
    host: String,
    port: u16,
    authority: String,
    base_path: String,
}

impl std::fmt::Display for Endpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}://{}{}", self.scheme.as_str(), self.authority, self.base_path)
    }
}

impl Endpoint {
    pub fn parse(raw: &str) -> Result<Self, Error> {
        let err = |reason| Error::Url { url: raw.to_owned(), reason };
        if raw.is_empty() || raw.len() > URL_BYTES_MAX {
            return Err(err("must be 1..=2048 bytes"));
        }
        if !raw.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(err("must hold printable ASCII without spaces"));
        }
        let (scheme, rest) = if let Some(rest) = raw.strip_prefix("https://") {
            (Scheme::Https, rest)
        } else if let Some(rest) = raw.strip_prefix("http://") {
            (Scheme::Http, rest)
        } else {
            return Err(err("must start with http:// or https://"));
        };
        if rest.contains(['?', '#', '@', '\\', '"']) {
            return Err(err("must not contain query, fragment, userinfo, backslash, or quotes"));
        }
        let (authority_raw, path_raw) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, ""),
        };
        if authority_raw.is_empty() {
            return Err(err("missing host"));
        }
        let (host, port_text) = if let Some(bracketed) = authority_raw.strip_prefix('[') {
            let (ipv6, tail) = bracketed.split_once(']').ok_or_else(|| err("invalid IPv6 host"))?;
            if tail.is_empty() {
                (ipv6, None)
            } else if let Some(port) = tail.strip_prefix(':') {
                (ipv6, Some(port))
            } else {
                return Err(err("invalid IPv6 authority"));
            }
        } else if authority_raw.contains(['[', ']']) {
            return Err(err("malformed host brackets"));
        } else if let Some((host, port)) = authority_raw.rsplit_once(':') {
            if host.contains(':') {
                return Err(err("unbracketed IPv6 host"));
            }
            (host, Some(port))
        } else {
            (authority_raw, None)
        };
        if host.is_empty() {
            return Err(err("missing host"));
        }
        let default_port = scheme.default_port();
        let port = match port_text {
            Some(text) => text.parse::<u16>().map_err(|_| err("invalid port"))?,
            None => default_port,
        };
        if port == 0 {
            return Err(err("port must not be zero"));
        }
        let authority = if host.contains(':') {
            if port == default_port { format!("[{host}]") } else { format!("[{host}]:{port}") }
        } else if port == default_port {
            host.to_owned()
        } else {
            format!("{host}:{port}")
        };
        if http::HeaderValue::from_str(&authority).is_err() {
            return Err(err("invalid Host header"));
        }
        let base_path = path_raw.trim_end_matches('/').to_owned();
        if scheme == Scheme::Https
            && rustls_pki_types::ServerName::try_from(host.to_owned()).is_err()
        {
            return Err(err("invalid TLS server name"));
        }
        let parsed = Self { scheme, host: host.to_owned(), port, authority, base_path };
        if http::Uri::try_from(parsed.exact_path()).is_err()
            || http::Uri::try_from(parsed.path_with_suffix("/")).is_err()
        {
            return Err(err("invalid URL path"));
        }
        assert!(parsed.port > 0);
        assert_ne!(parsed.host, "");
        Ok(parsed)
    }

    #[must_use]
    pub const fn is_https(&self) -> bool {
        matches!(self.scheme, Scheme::Https)
    }

    fn path_with_suffix(&self, suffix: &str) -> String {
        assert!(suffix.starts_with('/'));
        if self.base_path.is_empty() {
            suffix.to_owned()
        } else {
            format!("{}{suffix}", self.base_path)
        }
    }

    fn exact_path(&self) -> String {
        if self.base_path.is_empty() { "/".to_owned() } else { self.base_path.clone() }
    }
}

fn load_tls_config(ca_cert_file: Option<&std::path::Path>) -> Result<rustls::ClientConfig, Error> {
    let read_ca = |path: &std::path::Path| -> Result<Vec<u8>, Error> {
        let file = std::fs::File::open(path)
            .map_err(|error| Error::Tls(format!("cannot open {}: {error}", path.display())))?;
        let limit = u64::try_from(CA_CERT_PEM_BYTES_MAX + 1)
            .unwrap_or_else(|_| unreachable!("CA_CERT_PEM_BYTES_MAX fits in u64"));
        let mut bytes = Vec::new();
        file.take(limit)
            .read_to_end(&mut bytes)
            .map_err(|error| Error::Tls(format!("cannot read {}: {error}", path.display())))?;
        if bytes.len() > CA_CERT_PEM_BYTES_MAX {
            return Err(Error::Tls(format!(
                "{} exceeds {CA_CERT_PEM_BYTES_MAX} bytes",
                path.display()
            )));
        }
        assert!(bytes.len() <= CA_CERT_PEM_BYTES_MAX);
        Ok(bytes)
    };
    let pem_bytes = if let Some(path) = ca_cert_file {
        read_ca(path)?
    } else {
        let mut loaded = None;
        for candidate in CA_BUNDLE_CANDIDATES {
            let path = std::path::Path::new(candidate);
            if path.is_file() {
                loaded = Some(read_ca(path)?);
                break;
            }
        }
        loaded.ok_or_else(|| {
            Error::Tls("no CA certificate bundle found; set SSL_CERT_FILE".to_owned())
        })?
    };
    let mut roots = rustls::RootCertStore::empty();
    let mut added: usize = 0;
    for parsed in rustls_pki_types::CertificateDer::pem_slice_iter(&pem_bytes) {
        let cert = parsed.map_err(|error| Error::Tls(format!("invalid CA PEM: {error}")))?;
        roots.add(cert).map_err(|error| Error::Tls(format!("invalid CA cert: {error}")))?;
        added += 1;
    }
    if added == 0 {
        return Err(Error::Tls("CA certificate bundle contained zero certificates".to_owned()));
    }
    assert!(added > 0);
    #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| Error::Tls(format!("TLS protocol setup: {error}")))?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct HttpResponse {
    status: http::StatusCode,
    retry_after: Option<std::time::Duration>,
    body: bytes::Bytes,
}

#[derive(Debug)]
enum HttpError {
    Transport(String),
    RequestTooLarge,
    BodyTooLarge,
    Timeout,
    Cancelled,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport(message) => formatter.write_str(message),
            Self::RequestTooLarge => formatter.write_str("request body exceeded size limit"),
            Self::BodyTooLarge => formatter.write_str("response body exceeded size limit"),
            Self::Timeout => formatter.write_str("HTTP request timed out"),
            Self::Cancelled => formatter.write_str("HTTP request cancelled"),
        }
    }
}

async fn post_json(
    url: &Endpoint,
    path: &str,
    headers: &[(http::HeaderName, http::HeaderValue)],
    body: &serde_json::Value,
    tls: Option<&std::sync::Arc<rustls::ClientConfig>>,
    timeout: std::time::Duration,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<HttpResponse, HttpError> {
    assert!(path.starts_with('/'));
    assert!(!timeout.is_zero());
    let payload =
        serde_json::to_vec(body).map_err(|error| HttpError::Transport(error.to_string()))?;
    if payload.len() > REQUEST_BYTES_MAX {
        return Err(HttpError::RequestTooLarge);
    }
    let mut builder = http::Request::builder()
        .method(http::Method::POST)
        .uri(path)
        .header(http::header::HOST, &url.authority)
        .header(http::header::USER_AGENT, USER_AGENT)
        .header(http::header::CONTENT_TYPE, "application/json")
        .header(http::header::ACCEPT, "application/json")
        .header(http::header::CONNECTION, "close");
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    let request = builder
        .body(http_body_util::Full::new(bytes::Bytes::from(payload)))
        .map_err(|error| HttpError::Transport(error.to_string()))?;

    let exchange = async {
        let tcp = tokio::time::timeout(
            CONNECT_TIMEOUT,
            tokio::net::TcpStream::connect((url.host.as_str(), url.port)),
        )
        .await
        .map_err(|_| HttpError::Timeout)?
        .map_err(|error| HttpError::Transport(error.to_string()))?;
        drop(tcp.set_nodelay(true));

        let (response, _driver) = if url.is_https() {
            let tls_config = tls
                .ok_or_else(|| HttpError::Transport("TLS is not configured".to_owned()))?
                .clone();
            let server_name = rustls_pki_types::ServerName::try_from(url.host.clone())
                .map_err(|error| HttpError::Transport(error.to_string()))?;
            let connector = tokio_rustls::TlsConnector::from(tls_config);
            let stream = connector
                .connect(server_name, tcp)
                .await
                .map_err(|error| HttpError::Transport(error.to_string()))?;
            send_http1(stream, request).await?
        } else {
            send_http1(tcp, request).await?
        };
        read_response(response).await
    };

    let timed = tokio::time::timeout(timeout, exchange);
    match cancel.run_until_cancelled(timed).await {
        Some(Ok(result)) => result,
        Some(Err(_)) => Err(HttpError::Timeout),
        None => Err(HttpError::Cancelled),
    }
}

async fn send_http1<S>(
    stream: S,
    request: http::Request<http_body_util::Full<bytes::Bytes>>,
) -> Result<(http::Response<hyper::body::Incoming>, AbortOnDrop), HttpError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let io = hyper_util::rt::TokioIo::new(stream);
    let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
        .await
        .map_err(|error| HttpError::Transport(error.to_string()))?;
    let driver = AbortOnDrop(tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!(%error, "HTTP/1 connection closed");
        }
    }));
    let response = sender
        .send_request(request)
        .await
        .map_err(|error| HttpError::Transport(error.to_string()))?;
    Ok((response, driver))
}

async fn read_response(
    response: http::Response<hyper::body::Incoming>,
) -> Result<HttpResponse, HttpError> {
    let status = response.status();
    let retry_after = response
        .headers()
        .get(http::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .map(|seconds| std::time::Duration::from_secs(seconds).min(PAUSE_MAX));
    let mut body = response.into_body();
    let mut collected = Vec::new();
    let mut frames: usize = 0;
    while let Some(frame) = body.frame().await {
        frames += 1;
        if frames > RESPONSE_FRAMES_MAX {
            return Err(HttpError::BodyTooLarge);
        }
        let frame = frame.map_err(|error| HttpError::Transport(error.to_string()))?;
        if let Some(data) = frame.data_ref() {
            if collected.len().saturating_add(data.len()) > RESPONSE_BYTES_MAX {
                return Err(HttpError::BodyTooLarge);
            }
            collected.extend_from_slice(data);
        }
    }
    assert!(collected.len() <= RESPONSE_BYTES_MAX);
    Ok(HttpResponse { status, retry_after, body: bytes::Bytes::from(collected) })
}

#[derive(Debug, Clone)]
struct McpToolSpec {
    name: String,
    description: String,
    input_schema: serde_json::Value,
}

#[derive(serde::Deserialize)]
struct McpRpcResponse {
    #[serde(default)]
    result: Option<serde_json::Value>,
    #[serde(default)]
    error: Option<McpRpcError>,
}

#[derive(serde::Deserialize)]
struct McpRpcError {
    code: i64,
    message: String,
}

#[derive(serde::Deserialize)]
struct McpToolsListResult {
    #[serde(default)]
    tools: Vec<McpToolEntry>,
}

#[derive(serde::Deserialize)]
struct McpToolEntry {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(rename = "inputSchema", default)]
    input_schema: serde_json::Value,
}

#[derive(serde::Deserialize)]
struct McpToolCallResult {
    #[serde(default)]
    content: Vec<McpContentBlock>,
    #[serde(rename = "isError", default)]
    is_error: bool,
}

#[derive(serde::Deserialize)]
struct McpContentBlock {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

fn is_allowed_tool(name: &str) -> bool {
    crate::claude::READ_TOOLS.contains(&name)
}

fn bearer_header_from_str(token: &str) -> Result<(http::HeaderName, http::HeaderValue), HttpError> {
    let formatted = zeroize::Zeroizing::new(format!("Bearer {token}"));
    let mut value = http::HeaderValue::from_str(&formatted)
        .map_err(|_| HttpError::Transport("invalid MCP token header".to_owned()))?;
    value.set_sensitive(true);
    Ok((http::header::AUTHORIZATION, value))
}

async fn mcp_list_tools(
    url: &Endpoint,
    token: &str,
    tls: Option<&std::sync::Arc<rustls::ClientConfig>>,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<Vec<McpToolSpec>, HttpError> {
    let auth = bearer_header_from_str(token)?;
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {},
    });
    let response = post_json(
        url,
        &url.exact_path(),
        &[auth],
        &body,
        tls,
        crate::claude::TOOL_CALL_MAX,
        cancel,
    )
    .await?;
    if !response.status.is_success() {
        return Err(HttpError::Transport(format!("MCP tools/list returned {}", response.status)));
    }
    let rpc: McpRpcResponse = serde_json::from_slice(&response.body)
        .map_err(|error| HttpError::Transport(format!("MCP tools/list JSON: {error}")))?;
    if let Some(error) = rpc.error {
        return Err(HttpError::Transport(format!(
            "MCP tools/list error {}: {}",
            error.code, error.message
        )));
    }
    let result = rpc
        .result
        .ok_or_else(|| HttpError::Transport("MCP tools/list missing result".to_owned()))?;
    let parsed: McpToolsListResult = serde_json::from_value(result)
        .map_err(|error| HttpError::Transport(format!("MCP tools/list payload: {error}")))?;
    let mut seen = std::collections::BTreeSet::new();
    let mut specs = Vec::with_capacity(crate::claude::READ_TOOLS.len());
    for tool in parsed.tools {
        if !is_allowed_tool(&tool.name) || !seen.insert(tool.name.clone()) {
            continue;
        }
        let input_schema = if tool.input_schema.is_object() {
            tool.input_schema
        } else {
            serde_json::json!({ "type": "object", "properties": {} })
        };
        specs.push(McpToolSpec { name: tool.name, description: tool.description, input_schema });
        if specs.len() == crate::claude::READ_TOOLS.len() {
            break;
        }
    }
    assert!(specs.len() <= crate::claude::READ_TOOLS.len());
    Ok(specs)
}

struct ToolOutcome {
    content: String,
    is_error: bool,
}

async fn mcp_call_tool(
    url: &Endpoint,
    token: &str,
    tls: Option<&std::sync::Arc<rustls::ClientConfig>>,
    id: u64,
    name: &str,
    arguments: serde_json::Value,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<ToolOutcome, HttpError> {
    assert!(id > 0);
    if !is_allowed_tool(name) {
        return Ok(ToolOutcome {
            content: format!("tool '{name}' is not allowed"),
            is_error: true,
        });
    }
    assert!(is_allowed_tool(name));
    if !arguments.is_object() {
        return Ok(ToolOutcome {
            content: "tool arguments must be a JSON object".to_owned(),
            is_error: true,
        });
    }
    let auth = bearer_header_from_str(token)?;
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": arguments,
        },
    });
    let response = post_json(
        url,
        &url.exact_path(),
        &[auth],
        &body,
        tls,
        crate::claude::TOOL_CALL_MAX,
        cancel,
    )
    .await?;
    if matches!(response.status, http::StatusCode::UNAUTHORIZED | http::StatusCode::FORBIDDEN) {
        return Err(HttpError::Transport(format!("MCP server refused token: {}", response.status)));
    }
    if !response.status.is_success() {
        return Ok(ToolOutcome {
            content: format!("MCP server returned HTTP {}", response.status),
            is_error: true,
        });
    }
    let rpc: McpRpcResponse = match serde_json::from_slice(&response.body) {
        Ok(parsed) => parsed,
        Err(error) => {
            return Ok(ToolOutcome {
                content: format!("invalid MCP response JSON: {error}"),
                is_error: true,
            });
        },
    };
    if let Some(error) = rpc.error {
        return Ok(ToolOutcome {
            content: format!("JSON-RPC error {}: {}", error.code, error.message),
            is_error: true,
        });
    }
    let Some(result_val) = rpc.result else {
        return Ok(ToolOutcome {
            content: "MCP response missing result".to_owned(),
            is_error: true,
        });
    };
    let parsed: McpToolCallResult = match serde_json::from_value(result_val) {
        Ok(parsed) => parsed,
        Err(error) => {
            return Ok(ToolOutcome {
                content: format!("invalid MCP tool result: {error}"),
                is_error: true,
            });
        },
    };
    let mut text = String::new();
    for block in parsed.content {
        if block.kind != "text" {
            continue;
        }
        if !text.is_empty() {
            if text.len() >= TOOL_OUTPUT_BYTES_MAX {
                break;
            }
            text.push('\n');
        }
        let remaining = TOOL_OUTPUT_BYTES_MAX.saturating_sub(text.len());
        if remaining == 0 {
            break;
        }
        if block.text.len() <= remaining {
            text.push_str(&block.text);
        } else {
            let end = block.text.floor_char_boundary(remaining);
            text.push_str(&block.text[..end]);
            break;
        }
    }
    assert!(text.len() <= TOOL_OUTPUT_BYTES_MAX);
    Ok(ToolOutcome { content: text, is_error: parsed.is_error })
}

fn system_prompt(result_schema_json: &str) -> String {
    format!(
        "You are an automated garimpo analyst. Use the available read-only tools to gather \
         evidence before answering. When you have finished investigating, respond with ONLY a \
         single valid JSON object matching this JSON Schema (no markdown fences, no extra \
         commentary):\n{result_schema_json}"
    )
}

fn extract_json_object(text: &str, result_schema_json: &str) -> Option<String> {
    let trimmed = text.trim();
    let candidate = strip_json_fence(trimmed);
    let parsed: serde_json::Value = serde_json::from_str(candidate).ok()?;
    let object = parsed.as_object()?;
    let schema: serde_json::Value = serde_json::from_str(result_schema_json).ok()?;
    let schema_object = schema.as_object()?;
    if let Some(required) = schema_object.get("required").and_then(serde_json::Value::as_array) {
        for field in required {
            if let Some(name) = field.as_str()
                && !object.contains_key(name)
            {
                return None;
            }
        }
    }
    let encoded = parsed.to_string();
    assert!(encoded.starts_with('{'));
    Some(encoded)
}

fn strip_json_fence(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("```") else {
        return text;
    };
    let Some(without_close) = rest.strip_suffix("```") else {
        return text;
    };
    if let Some((first_line, body)) = without_close.split_once('\n') {
        let info = first_line.trim_end_matches('\r').trim();
        if info.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
            return body.trim();
        }
    }
    without_close.trim()
}

fn map_provider_status(
    status: http::StatusCode,
    retry_after: Option<std::time::Duration>,
    usage: &crate::harness::Usage,
) -> crate::harness::Outcome {
    match status.as_u16() {
        429 => crate::harness::Outcome::Paused {
            why: crate::harness::Pause::UsageLimit,
            lasts: retry_after.unwrap_or(PAUSE_DEFAULT),
        },
        401 | 403 => crate::harness::Outcome::Paused {
            why: crate::harness::Pause::SignedOut,
            lasts: PAUSE_DEFAULT,
        },
        500..=599 => crate::harness::Outcome::Paused {
            why: crate::harness::Pause::ProviderDown,
            lasts: PROVIDER_DOWN_PAUSE,
        },
        _ => crate::harness::Outcome::Failed { usage: Some(usage.clone()) },
    }
}

fn user_content(
    ask: &crate::harness::Ask<'_>,
    image_block: impl Fn(String) -> serde_json::Value,
) -> serde_json::Value {
    if ask.images.is_empty() {
        return serde_json::Value::String(ask.prompt.to_owned());
    }
    let mut blocks = vec![serde_json::json!({ "type": "text", "text": ask.prompt })];
    for image in ask.images {
        let data = base64::engine::general_purpose::STANDARD.encode(&image.webp);
        blocks.push(serde_json::json!({ "type": "text", "text": image.label }));
        blocks.push(image_block(data));
    }
    serde_json::Value::Array(blocks)
}

#[derive(serde::Deserialize)]
struct AnthropicResponse {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    content: Vec<serde_json::Value>,
    #[serde(default)]
    usage: Option<AnthropicUsage>,
}

#[derive(serde::Deserialize)]
struct AnthropicUsage {
    #[serde(rename = "input_tokens", default)]
    input: u64,
    #[serde(rename = "cache_creation_input_tokens", default)]
    cache_creation_input: u64,
    #[serde(rename = "cache_read_input_tokens", default)]
    cache_read_input: u64,
    #[serde(rename = "output_tokens", default)]
    output: u64,
}

#[derive(serde::Deserialize)]
struct OpenAiResponse {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
    #[serde(default)]
    usage: Option<OpenAiUsage>,
}

#[derive(serde::Deserialize)]
struct OpenAiChoice {
    #[serde(default)]
    message: Option<OpenAiMessage>,
}

#[derive(serde::Deserialize)]
struct OpenAiMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<OpenAiToolCall>,
}

#[derive(serde::Deserialize, serde::Serialize, Clone)]
struct OpenAiToolCall {
    id: String,
    #[serde(rename = "type", default = "default_function_kind")]
    kind: String,
    function: OpenAiFunctionCall,
}

fn default_function_kind() -> String {
    "function".to_owned()
}

#[derive(serde::Deserialize, serde::Serialize, Clone)]
struct OpenAiFunctionCall {
    name: String,
    #[serde(default)]
    arguments: String,
}

#[derive(serde::Deserialize)]
struct OpenAiUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
}

struct PendingToolCall {
    id: String,
    name: String,
    arguments: Result<serde_json::Value, String>,
}

struct ParsedResponse {
    model: Option<String>,
    input_tokens: u64,
    output_tokens: u64,
    turn: ParsedTurn,
}

enum ParsedTurn {
    Text(String),
    ToolCalls(Vec<PendingToolCall>),
    InvalidAnswer,
    Failed,
}

trait ProviderProtocol {
    fn name(&self) -> &'static str;
    fn path(&self) -> &str;
    fn headers(&self) -> &[(http::HeaderName, http::HeaderValue)];
    fn build_request_body(&self, model: &str) -> serde_json::Value;
    fn parse_response(&mut self, body: &[u8]) -> Result<ParsedResponse, serde_json::Error>;
    fn record_tool_results(&mut self, results: Vec<(String, ToolOutcome)>);
}

fn non_empty_str<'a>(block: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    block.get(key).and_then(serde_json::Value::as_str).filter(|value| !value.is_empty())
}

fn attach_tools(mut body: serde_json::Value, tool_defs: &[serde_json::Value]) -> serde_json::Value {
    if !tool_defs.is_empty() {
        body["tools"] = serde_json::Value::Array(tool_defs.to_vec());
    }
    body
}

struct AnthropicProtocol {
    messages: Vec<serde_json::Value>,
    system: String,
    tool_defs: Vec<serde_json::Value>,
    path: String,
    headers: [(http::HeaderName, http::HeaderValue); 2],
}

impl AnthropicProtocol {
    fn new(harness: &ApiHarness, ask: &crate::harness::Ask<'_>, tools: &[McpToolSpec]) -> Self {
        let content = user_content(ask, |data| {
            serde_json::json!({
                "type": "image",
                "source": { "type": "base64", "media_type": "image/webp", "data": data },
            })
        });
        let tool_defs = tools
            .iter()
            .map(|spec| {
                serde_json::json!({
                    "name": spec.name, "description": spec.description,
                    "input_schema": spec.input_schema,
                })
            })
            .collect();
        Self {
            messages: vec![serde_json::json!({ "role": "user", "content": content })],
            system: system_prompt(ask.result_schema_json),
            tool_defs,
            path: harness.api_url.path_with_suffix(ANTHROPIC_PATH),
            headers: [
                harness.api_key.raw_header(http::HeaderName::from_static("x-api-key")),
                (
                    http::HeaderName::from_static("anthropic-version"),
                    http::HeaderValue::from_static(ANTHROPIC_VERSION),
                ),
            ],
        }
    }
}

impl ProviderProtocol for AnthropicProtocol {
    fn name(&self) -> &'static str {
        ANTHROPIC_NAME
    }

    fn path(&self) -> &str {
        &self.path
    }

    fn headers(&self) -> &[(http::HeaderName, http::HeaderValue)] {
        &self.headers
    }

    fn build_request_body(&self, model: &str) -> serde_json::Value {
        attach_tools(
            serde_json::json!({
                "model": model, "max_tokens": MAX_TOKENS,
                "system": self.system, "messages": self.messages,
            }),
            &self.tool_defs,
        )
    }

    fn parse_response(&mut self, body: &[u8]) -> Result<ParsedResponse, serde_json::Error> {
        let parsed: AnthropicResponse = serde_json::from_slice(body)?;
        let (input_tokens, output_tokens) = parsed.usage.map_or((0, 0), |u| {
            (
                u.input.saturating_add(u.cache_creation_input).saturating_add(u.cache_read_input),
                u.output,
            )
        });
        let turn = 'turn: {
            let mut tool_calls = Vec::new();
            let mut text = String::new();
            for block in &parsed.content {
                match block.get("type").and_then(serde_json::Value::as_str) {
                    Some("text") => {
                        if let Some(chunk) = block.get("text").and_then(serde_json::Value::as_str) {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            text.push_str(chunk);
                        }
                    },
                    Some("tool_use") => {
                        let Some(id) = non_empty_str(block, "id") else {
                            tracing::warn!(provider = ANTHROPIC_NAME, "tool_use block missing id");
                            break 'turn ParsedTurn::Failed;
                        };
                        let Some(name) = non_empty_str(block, "name") else {
                            tracing::warn!(
                                provider = ANTHROPIC_NAME,
                                "tool_use block missing name"
                            );
                            break 'turn ParsedTurn::Failed;
                        };
                        let input = block
                            .get("input")
                            .filter(|value| !value.is_null())
                            .cloned()
                            .unwrap_or_else(|| serde_json::json!({}));
                        tool_calls.push(PendingToolCall {
                            id: id.to_owned(),
                            name: name.to_owned(),
                            arguments: Ok(input),
                        });
                    },
                    _ => {},
                }
            }
            if tool_calls.is_empty() {
                break 'turn ParsedTurn::Text(text);
            }
            self.messages
                .push(serde_json::json!({ "role": "assistant", "content": parsed.content }));
            ParsedTurn::ToolCalls(tool_calls)
        };
        Ok(ParsedResponse { model: parsed.model, input_tokens, output_tokens, turn })
    }

    fn record_tool_results(&mut self, results: Vec<(String, ToolOutcome)>) {
        let blocks: Vec<_> = results
            .into_iter()
            .map(|(id, o)| {
                serde_json::json!({
                    "type": "tool_result", "tool_use_id": id,
                    "content": o.content, "is_error": o.is_error,
                })
            })
            .collect();
        self.messages.push(serde_json::json!({ "role": "user", "content": blocks }));
    }
}

struct OpenAiProtocol {
    messages: Vec<serde_json::Value>,
    tool_defs: Vec<serde_json::Value>,
    path: String,
    headers: [(http::HeaderName, http::HeaderValue); 1],
}

impl OpenAiProtocol {
    fn new(harness: &ApiHarness, ask: &crate::harness::Ask<'_>, tools: &[McpToolSpec]) -> Self {
        let content = user_content(ask, |data| {
            serde_json::json!({
                "type": "image_url",
                "image_url": { "url": format!("data:image/webp;base64,{data}") },
            })
        });
        let tool_defs = tools
            .iter()
            .map(|spec| {
                serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": spec.name, "description": spec.description,
                        "parameters": spec.input_schema,
                    },
                })
            })
            .collect();
        Self {
            messages: vec![
                serde_json::json!({
                    "role": "system", "content": system_prompt(ask.result_schema_json),
                }),
                serde_json::json!({ "role": "user", "content": content }),
            ],
            tool_defs,
            path: harness.api_url.path_with_suffix(OPENAI_PATH),
            headers: [harness.api_key.bearer_header()],
        }
    }
}

impl ProviderProtocol for OpenAiProtocol {
    fn name(&self) -> &'static str {
        OPENAI_NAME
    }

    fn path(&self) -> &str {
        &self.path
    }

    fn headers(&self) -> &[(http::HeaderName, http::HeaderValue)] {
        &self.headers
    }

    fn build_request_body(&self, model: &str) -> serde_json::Value {
        attach_tools(
            serde_json::json!({
                "model": model, "max_tokens": MAX_TOKENS,
                "response_format": { "type": "json_object" }, "messages": self.messages,
            }),
            &self.tool_defs,
        )
    }

    fn parse_response(&mut self, body: &[u8]) -> Result<ParsedResponse, serde_json::Error> {
        let parsed: OpenAiResponse = serde_json::from_slice(body)?;
        let (input_tokens, output_tokens) =
            parsed.usage.map_or((0, 0), |u| (u.prompt_tokens, u.completion_tokens));
        let turn = 'turn: {
            let Some(message) = parsed.choices.into_iter().find_map(|choice| choice.message) else {
                break 'turn ParsedTurn::InvalidAnswer;
            };
            if message.tool_calls.is_empty() {
                break 'turn ParsedTurn::Text(message.content.unwrap_or_default());
            }
            if message.tool_calls.iter().any(|c| c.id.is_empty() || c.function.name.is_empty()) {
                tracing::warn!(provider = OPENAI_NAME, "tool_call missing id or function name");
                break 'turn ParsedTurn::Failed;
            }
            self.messages.push(serde_json::json!({
                "role": "assistant", "content": message.content,
                "tool_calls": message.tool_calls,
            }));
            let tool_calls = message
                .tool_calls
                .into_iter()
                .map(|tool_call| {
                    let arguments = if tool_call.function.arguments.trim().is_empty() {
                        Ok(serde_json::json!({}))
                    } else {
                        serde_json::from_str(&tool_call.function.arguments)
                            .map_err(|error| format!("invalid tool arguments JSON: {error}"))
                    };
                    PendingToolCall { id: tool_call.id, name: tool_call.function.name, arguments }
                })
                .collect();
            ParsedTurn::ToolCalls(tool_calls)
        };
        Ok(ParsedResponse { model: parsed.model, input_tokens, output_tokens, turn })
    }

    fn record_tool_results(&mut self, results: Vec<(String, ToolOutcome)>) {
        for (id, outcome) in results {
            let content = if outcome.is_error && outcome.content.is_empty() {
                "tool returned an error".to_owned()
            } else {
                outcome.content
            };
            self.messages.push(
                serde_json::json!({ "role": "tool", "tool_call_id": id, "content": content }),
            );
        }
    }
}

pub struct ApiHarness {
    provider: Provider,
    model: crate::harness::ModelName,
    api_url: Endpoint,
    api_key: ApiKey,
    tls: Option<std::sync::Arc<rustls::ClientConfig>>,
}

impl ApiHarness {
    pub fn new(
        provider: Provider,
        model: crate::harness::ModelName,
        api_url: Endpoint,
        api_key: ApiKey,
        require_tls: bool,
        ca_cert_file: Option<&std::path::Path>,
    ) -> Result<Self, Error> {
        let tls = if api_url.is_https() || require_tls || ca_cert_file.is_some() {
            Some(std::sync::Arc::new(load_tls_config(ca_cert_file)?))
        } else {
            None
        };
        if api_url.is_https() {
            assert!(tls.is_some());
        }
        if require_tls {
            assert!(tls.is_some());
        }
        Ok(Self { provider, model, api_url, api_key, tls })
    }

    fn record_model(&self, usage: &mut crate::harness::Usage, reported: Option<&str>) {
        if let Some(name) = reported
            && let Ok(valid) = crate::harness::ModelName::parse(name)
        {
            usage.model = Some(valid.into_string());
        } else if usage.model.is_none() {
            usage.model = Some(self.model.as_str().to_owned());
        }
    }

    async fn analyze(
        &self,
        ask: &crate::harness::Ask<'_>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> crate::harness::Outcome {
        let Ok(mcp_url) = Endpoint::parse(ask.mcp_url) else {
            tracing::warn!(url = ask.mcp_url, "invalid MCP URL");
            return crate::harness::Outcome::Failed { usage: None };
        };
        let tools = match mcp_list_tools(&mcp_url, ask.mcp_token, self.tls.as_ref(), &cancel).await
        {
            Ok(tools) => tools,
            Err(HttpError::Cancelled) => {
                return crate::harness::Outcome::Failed { usage: None };
            },
            Err(error) => {
                tracing::warn!(%error, "failed to list MCP tools");
                return crate::harness::Outcome::Failed { usage: None };
            },
        };
        match self.provider {
            Provider::Anthropic => {
                self.run_turn_loop(
                    AnthropicProtocol::new(self, ask, &tools),
                    ask,
                    &mcp_url,
                    &cancel,
                )
                .await
            },
            Provider::OpenAi => {
                self.run_turn_loop(OpenAiProtocol::new(self, ask, &tools), ask, &mcp_url, &cancel)
                    .await
            },
        }
    }

    async fn run_turn_loop<P: ProviderProtocol>(
        &self,
        mut protocol: P,
        ask: &crate::harness::Ask<'_>,
        mcp_url: &Endpoint,
        cancel: &tokio_util::sync::CancellationToken,
    ) -> crate::harness::Outcome {
        let mut usage = crate::harness::Usage {
            model: Some(self.model.as_str().to_owned()),
            ..Default::default()
        };
        let turns_max = ask.turns_max.clamp(1, TURNS_LIMIT_MAX);
        assert!((1..=TURNS_LIMIT_MAX).contains(&turns_max));
        let mut call_id: u64 = 1;

        for _turn in 0..turns_max {
            let body = protocol.build_request_body(self.model.as_str());
            let response = match post_json(
                &self.api_url,
                protocol.path(),
                protocol.headers(),
                &body,
                self.tls.as_ref(),
                REQUEST_TIMEOUT,
                cancel,
            )
            .await
            {
                Ok(response) => response,
                Err(HttpError::Cancelled) => {
                    return crate::harness::Outcome::Failed { usage: Some(usage) };
                },
                Err(error) => {
                    tracing::warn!(provider = protocol.name(), %error, "provider request failed");
                    return crate::harness::Outcome::Failed { usage: Some(usage) };
                },
            };
            if !response.status.is_success() {
                tracing::warn!(
                    provider = protocol.name(),
                    status = %response.status,
                    "provider returned an error"
                );
                return map_provider_status(response.status, response.retry_after, &usage);
            }
            let parsed = match protocol.parse_response(&response.body) {
                Ok(parsed) => parsed,
                Err(error) => {
                    tracing::warn!(provider = protocol.name(), %error, "invalid response JSON");
                    return crate::harness::Outcome::Failed { usage: Some(usage) };
                },
            };
            self.record_model(&mut usage, parsed.model.as_deref());
            usage.input_tokens = usage.input_tokens.saturating_add(parsed.input_tokens);
            usage.output_tokens = usage.output_tokens.saturating_add(parsed.output_tokens);
            let tool_calls = match parsed.turn {
                ParsedTurn::InvalidAnswer => {
                    return crate::harness::Outcome::InvalidAnswer { usage };
                },
                ParsedTurn::Failed => {
                    return crate::harness::Outcome::Failed { usage: Some(usage) };
                },
                ParsedTurn::Text(text) => {
                    return match extract_json_object(&text, ask.result_schema_json) {
                        Some(result_json) => {
                            crate::harness::Outcome::Answered { result_json, usage, pause: None }
                        },
                        None => crate::harness::Outcome::InvalidAnswer { usage },
                    };
                },
                ParsedTurn::ToolCalls(tool_calls) => tool_calls,
            };
            if tool_calls.len() > TOOL_CALLS_PER_TURN_MAX {
                tracing::warn!(
                    provider = protocol.name(),
                    limit = TOOL_CALLS_PER_TURN_MAX,
                    "turn exceeded max tool calls"
                );
                return crate::harness::Outcome::Failed { usage: Some(usage) };
            }
            assert!(tool_calls.len() <= TOOL_CALLS_PER_TURN_MAX);
            let mut results = Vec::with_capacity(tool_calls.len());
            for call in tool_calls {
                call_id += 1;
                let outcome = match call.arguments {
                    Ok(arguments) => match mcp_call_tool(
                        mcp_url,
                        ask.mcp_token,
                        self.tls.as_ref(),
                        call_id,
                        &call.name,
                        arguments,
                        cancel,
                    )
                    .await
                    {
                        Ok(outcome) => outcome,
                        Err(HttpError::Cancelled) => {
                            return crate::harness::Outcome::Failed { usage: Some(usage) };
                        },
                        Err(error) => {
                            tracing::warn!(%error, tool = call.name, "MCP tool call failed");
                            return crate::harness::Outcome::Failed { usage: Some(usage) };
                        },
                    },
                    Err(message) => ToolOutcome { content: message, is_error: true },
                };
                results.push((call.id, outcome));
            }
            protocol.record_tool_results(results);
        }
        tracing::warn!(
            provider = protocol.name(),
            turns_max,
            "reached max turns without an answer"
        );
        crate::harness::Outcome::Failed { usage: Some(usage) }
    }
}

impl crate::harness::Harness for ApiHarness {
    fn name(&self) -> &'static str {
        self.provider.as_str()
    }

    fn run<'a>(
        &'a self,
        ask: &'a crate::harness::Ask<'a>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> crate::harness::Running<'a> {
        Box::pin(self.analyze(ask, cancel))
    }
}

#[cfg(test)]
mod tests {
    use crate::harness::Harness as _;
    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    struct RecordedRequest {
        path: String,
        headers: std::collections::BTreeMap<String, String>,
        body: serde_json::Value,
    }

    struct MockResponse {
        status: u16,
        headers: Vec<(&'static str, String)>,
        body: serde_json::Value,
    }

    impl MockResponse {
        fn ok(body: serde_json::Value) -> Self {
            Self { status: 200, headers: Vec::new(), body }
        }

        fn status(
            status: u16,
            headers: Vec<(&'static str, String)>,
            body: serde_json::Value,
        ) -> Self {
            Self { status, headers, body }
        }
    }

    struct MockServer {
        url: String,
        recorded: std::sync::Arc<std::sync::Mutex<Vec<RecordedRequest>>>,
        handle: tokio::task::JoinHandle<()>,
    }

    impl Drop for MockServer {
        fn drop(&mut self) {
            self.handle.abort();
        }
    }

    impl MockServer {
        async fn start(responses: Vec<MockResponse>) -> Self {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let recorded = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let recorded_clone = std::sync::Arc::clone(&recorded);
            let queue = std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::VecDeque::from(responses),
            ));
            let handle = tokio::spawn(async move {
                loop {
                    let Ok((mut stream, _)) = listener.accept().await else {
                        break;
                    };
                    let request = read_http_request(&mut stream).await;
                    recorded_clone.lock().unwrap().push(request);
                    let response = queue
                        .lock()
                        .unwrap()
                        .pop_front()
                        .unwrap_or_else(|| MockResponse::ok(serde_json::json!({})));
                    let payload = serde_json::to_vec(&response.body).unwrap();
                    let mut raw = format!(
                        "HTTP/1.1 {} Test\r\nContent-Type: application/json\r\nContent-Length: \
                         {}\r\nConnection: close\r\n",
                        response.status,
                        payload.len()
                    );
                    for (name, value) in response.headers {
                        raw.push_str(name);
                        raw.push_str(": ");
                        raw.push_str(&value);
                        raw.push_str("\r\n");
                    }
                    raw.push_str("\r\n");
                    drop(stream.write_all(raw.as_bytes()).await);
                    drop(stream.write_all(&payload).await);
                    drop(stream.shutdown().await);
                }
            });
            Self { url: format!("http://127.0.0.1:{port}"), recorded, handle }
        }

        fn requests(&self) -> Vec<RecordedRequest> {
            self.recorded.lock().unwrap().drain(..).collect()
        }
    }

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> RecordedRequest {
        let mut buf = Vec::new();
        let mut chunk = [0_u8; 4096];
        let head_end;
        loop {
            let read = stream.read(&mut chunk).await.unwrap();
            assert!(read > 0, "unexpected EOF before headers");
            buf.extend_from_slice(&chunk[..read]);
            if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
                head_end = pos + 4;
                break;
            }
        }
        let head = std::str::from_utf8(&buf[..head_end]).unwrap();
        let mut lines = head.split("\r\n");
        let request_line = lines.next().unwrap();
        let path = request_line.split_whitespace().nth(1).unwrap().to_owned();
        let mut headers = std::collections::BTreeMap::new();
        let mut content_length = 0_usize;
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                let key = name.trim().to_ascii_lowercase();
                let val = value.trim().to_owned();
                if key == "content-length" {
                    content_length = val.parse().unwrap();
                }
                headers.insert(key, val);
            }
        }
        while buf.len() < head_end + content_length {
            let read = stream.read(&mut chunk).await.unwrap();
            assert!(read > 0, "unexpected EOF in body");
            buf.extend_from_slice(&chunk[..read]);
        }
        let body = serde_json::from_slice(&buf[head_end..head_end + content_length]).unwrap();
        RecordedRequest { path, headers, body }
    }

    fn mcp_tools_list_response() -> MockResponse {
        MockResponse::ok(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "tools": [
                    {
                        "name": "list_runs",
                        "description": "List recent CI runs",
                        "inputSchema": { "type": "object", "properties": {} }
                    },
                    {
                        "name": "trigger_run",
                        "description": "Write tool that must be filtered out",
                        "inputSchema": { "type": "object", "properties": {} }
                    }
                ]
            }
        }))
    }

    fn mcp_tool_call_response(text: &str) -> MockResponse {
        MockResponse::ok(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "content": [{ "type": "text", "text": text }],
                "isError": false
            }
        }))
    }

    #[tokio::test]
    async fn anthropic_multi_turn_tool_loop_multimodal_and_usage() {
        let mcp = MockServer::start(vec![
            mcp_tools_list_response(),
            mcp_tool_call_response(r#"{"runs":[{"id":"r1"}]}"#),
        ])
        .await;
        let provider = MockServer::start(vec![
            MockResponse::ok(serde_json::json!({
                "model": "claude-sonnet-4-20250514",
                "content": [
                    {
                        "type": "tool_use",
                        "id": "tu_1",
                        "name": "list_runs",
                        "input": { "limit": 5 }
                    }
                ],
                "usage": {
                    "input_tokens": 100,
                    "cache_creation_input_tokens": 20,
                    "cache_read_input_tokens": 5,
                    "output_tokens": 15
                }
            })),
            MockResponse::ok(serde_json::json!({
                "model": "claude-sonnet-4-20250514",
                "content": [
                    { "type": "text", "text": "```json\n{\"summary\":\"all good\"}\n```" }
                ],
                "usage": {
                    "input_tokens": 200,
                    "output_tokens": 30
                }
            })),
        ])
        .await;

        let harness = super::ApiHarness::new(
            super::Provider::Anthropic,
            crate::harness::ModelName::parse("claude-sonnet-4-20250514").unwrap(),
            super::Endpoint::parse(&provider.url).unwrap(),
            super::ApiKey::new("sk-ant-test-key").unwrap(),
            false,
            None,
        )
        .unwrap();
        assert_eq!(harness.name(), "anthropic");

        let images = [crate::harness::Image {
            label: "Desktop screenshot:".to_owned(),
            webp: vec![0x52, 0x49, 0x46, 0x46],
        }];
        let mcp_url = format!("{}/mcp", mcp.url);
        let ask = crate::harness::Ask {
            prompt: "Analyze this project",
            images: &images,
            result_schema_json: r#"{"type":"object","required":["summary"]}"#,
            mcp_url: &mcp_url,
            mcp_token: "gmcp_token_123",
            turns_max: 5,
        };
        let outcome = harness.run(&ask, tokio_util::sync::CancellationToken::new()).await;
        assert_eq!(
            outcome,
            crate::harness::Outcome::Answered {
                result_json: r#"{"summary":"all good"}"#.to_owned(),
                usage: crate::harness::Usage {
                    model: Some("claude-sonnet-4-20250514".to_owned()),
                    input_tokens: 325,
                    output_tokens: 45,
                    cost_microusd: None,
                },
                pause: None,
            }
        );

        let provider_reqs = provider.requests();
        assert_eq!(provider_reqs.len(), 2);
        assert_eq!(provider_reqs[0].path, "/v1/messages");
        assert_eq!(provider_reqs[0].headers["x-api-key"], "sk-ant-test-key");
        assert_eq!(provider_reqs[0].headers["anthropic-version"], super::ANTHROPIC_VERSION);
        let tools = provider_reqs[0].body["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], "list_runs");
        let user_content = provider_reqs[0].body["messages"][0]["content"].as_array().unwrap();
        assert_eq!(user_content.len(), 3);
        assert_eq!(user_content[2]["type"], "image");
        assert_eq!(user_content[2]["source"]["media_type"], "image/webp");
        assert_eq!(user_content[2]["source"]["data"], "UklGRg==");

        let mcp_reqs = mcp.requests();
        assert_eq!(mcp_reqs.len(), 2);
        assert_eq!(mcp_reqs[0].headers["authorization"], "Bearer gmcp_token_123");
        assert_eq!(mcp_reqs[0].body["method"], "tools/list");
        assert_eq!(mcp_reqs[1].body["method"], "tools/call");
        assert_eq!(mcp_reqs[1].body["params"]["name"], "list_runs");
    }

    #[tokio::test]
    async fn openai_multi_turn_tool_loop_multimodal_and_usage() {
        let mcp = MockServer::start(vec![
            mcp_tools_list_response(),
            mcp_tool_call_response(r#"{"runs":[]}"#),
        ])
        .await;
        let provider = MockServer::start(vec![
            MockResponse::ok(serde_json::json!({
                "model": "gpt-4.1",
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": null,
                        "tool_calls": [{
                            "id": "call_1",
                            "type": "function",
                            "function": {
                                "name": "list_runs",
                                "arguments": "{\"limit\":3}"
                            }
                        }]
                    }
                }],
                "usage": { "prompt_tokens": 50, "completion_tokens": 10 }
            })),
            MockResponse::ok(serde_json::json!({
                "model": "gpt-4.1",
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": "{\"summary\":\"checked\"}"
                    }
                }],
                "usage": { "prompt_tokens": 90, "completion_tokens": 20 }
            })),
        ])
        .await;

        let harness = super::ApiHarness::new(
            super::Provider::OpenAi,
            crate::harness::ModelName::parse("gpt-4.1").unwrap(),
            super::Endpoint::parse(&provider.url).unwrap(),
            super::ApiKey::new("sk-openai-test").unwrap(),
            false,
            None,
        )
        .unwrap();
        assert_eq!(harness.name(), "openai");

        let images = [crate::harness::Image {
            label: "Mobile screenshot:".to_owned(),
            webp: vec![0x52, 0x49, 0x46, 0x46],
        }];
        let mcp_url = format!("{}/mcp", mcp.url);
        let ask = crate::harness::Ask {
            prompt: "Inspect mobile layout",
            images: &images,
            result_schema_json: r#"{"type":"object","required":["summary"]}"#,
            mcp_url: &mcp_url,
            mcp_token: "gmcp_token_456",
            turns_max: 5,
        };
        let outcome = harness.run(&ask, tokio_util::sync::CancellationToken::new()).await;
        assert_eq!(
            outcome,
            crate::harness::Outcome::Answered {
                result_json: r#"{"summary":"checked"}"#.to_owned(),
                usage: crate::harness::Usage {
                    model: Some("gpt-4.1".to_owned()),
                    input_tokens: 140,
                    output_tokens: 30,
                    cost_microusd: None,
                },
                pause: None,
            }
        );

        let provider_reqs = provider.requests();
        assert_eq!(provider_reqs.len(), 2);
        assert_eq!(provider_reqs[0].path, "/v1/chat/completions");
        assert_eq!(provider_reqs[0].headers["authorization"], "Bearer sk-openai-test");
        assert_eq!(provider_reqs[0].body["response_format"]["type"], "json_object");
        let tools = provider_reqs[0].body["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["function"]["name"], "list_runs");
        let user_content = provider_reqs[0].body["messages"][1]["content"].as_array().unwrap();
        assert_eq!(user_content[2]["type"], "image_url");
        assert_eq!(user_content[2]["image_url"]["url"], "data:image/webp;base64,UklGRg==");
        assert_eq!(provider_reqs[1].body["messages"][3]["role"], "tool");
        assert_eq!(provider_reqs[1].body["messages"][3]["tool_call_id"], "call_1");
    }

    #[tokio::test]
    async fn provider_http_errors_map_to_pauses() {
        for (status, retry_after, expected_why, expected_secs) in [
            (429, Some("120"), crate::harness::Pause::UsageLimit, 120),
            (429, None, crate::harness::Pause::UsageLimit, 900),
            (401, None, crate::harness::Pause::SignedOut, 900),
            (403, None, crate::harness::Pause::SignedOut, 900),
            (500, None, crate::harness::Pause::ProviderDown, 300),
            (529, None, crate::harness::Pause::ProviderDown, 300),
        ] {
            let mcp = MockServer::start(vec![mcp_tools_list_response()]).await;
            let headers =
                retry_after.map_or_default(|seconds| vec![("Retry-After", seconds.to_owned())]);
            let provider = MockServer::start(vec![MockResponse::status(
                status,
                headers,
                serde_json::json!({}),
            )])
            .await;
            let harness = super::ApiHarness::new(
                super::Provider::OpenAi,
                crate::harness::ModelName::parse("gpt-4.1").unwrap(),
                super::Endpoint::parse(&provider.url).unwrap(),
                super::ApiKey::new("sk-test").unwrap(),
                false,
                None,
            )
            .unwrap();
            let mcp_url = format!("{}/mcp", mcp.url);
            let ask = crate::harness::Ask {
                prompt: "check",
                images: &[],
                result_schema_json: r#"{"type":"object"}"#,
                mcp_url: &mcp_url,
                mcp_token: "gmcp_tok",
                turns_max: 2,
            };
            let outcome = harness.run(&ask, tokio_util::sync::CancellationToken::new()).await;
            assert_eq!(
                outcome,
                crate::harness::Outcome::Paused {
                    why: expected_why,
                    lasts: std::time::Duration::from_secs(expected_secs),
                },
                "status={status} retry_after={retry_after:?}"
            );
        }
    }

    #[tokio::test]
    async fn disallowed_tool_is_never_sent_to_mcp_and_turns_max_is_enforced() {
        let mcp = MockServer::start(vec![mcp_tools_list_response()]).await;
        let provider = MockServer::start(vec![MockResponse::ok(serde_json::json!({
            "model": "claude-sonnet-4-20250514",
            "content": [
                { "type": "tool_use", "id": "tu_bad", "name": "trigger_run", "input": {} }
            ],
            "usage": { "input_tokens": 10, "output_tokens": 5 }
        }))])
        .await;
        let harness = super::ApiHarness::new(
            super::Provider::Anthropic,
            crate::harness::ModelName::parse("claude-sonnet-4-20250514").unwrap(),
            super::Endpoint::parse(&provider.url).unwrap(),
            super::ApiKey::new("sk-ant-test").unwrap(),
            false,
            None,
        )
        .unwrap();
        let mcp_url = format!("{}/mcp", mcp.url);
        let ask = crate::harness::Ask {
            prompt: "check",
            images: &[],
            result_schema_json: r#"{"type":"object"}"#,
            mcp_url: &mcp_url,
            mcp_token: "gmcp_tok",
            turns_max: 1,
        };
        let outcome = harness.run(&ask, tokio_util::sync::CancellationToken::new()).await;
        assert_eq!(
            outcome,
            crate::harness::Outcome::Failed {
                usage: Some(crate::harness::Usage {
                    model: Some("claude-sonnet-4-20250514".to_owned()),
                    input_tokens: 10,
                    output_tokens: 5,
                    cost_microusd: None,
                }),
            }
        );
        let mcp_reqs = mcp.requests();
        assert_eq!(mcp_reqs.len(), 1);
        assert_eq!(mcp_reqs[0].body["method"], "tools/list");
    }

    #[tokio::test]
    async fn invalid_structured_output_returns_invalid_answer() {
        let mcp = MockServer::start(vec![mcp_tools_list_response()]).await;
        let provider = MockServer::start(vec![MockResponse::ok(serde_json::json!({
            "model": "gpt-4.1",
            "choices": [{
                "message": { "role": "assistant", "content": "{\"wrong_field\":true}" }
            }],
            "usage": { "prompt_tokens": 12, "completion_tokens": 4 }
        }))])
        .await;
        let harness = super::ApiHarness::new(
            super::Provider::OpenAi,
            crate::harness::ModelName::parse("gpt-4.1").unwrap(),
            super::Endpoint::parse(&provider.url).unwrap(),
            super::ApiKey::new("sk-test").unwrap(),
            false,
            None,
        )
        .unwrap();
        let mcp_url = format!("{}/mcp", mcp.url);
        let ask = crate::harness::Ask {
            prompt: "check",
            images: &[],
            result_schema_json: r#"{"type":"object","required":["summary"]}"#,
            mcp_url: &mcp_url,
            mcp_token: "gmcp_tok",
            turns_max: 2,
        };
        let outcome = harness.run(&ask, tokio_util::sync::CancellationToken::new()).await;
        assert_eq!(
            outcome,
            crate::harness::Outcome::InvalidAnswer {
                usage: crate::harness::Usage {
                    model: Some("gpt-4.1".to_owned()),
                    input_tokens: 12,
                    output_tokens: 4,
                    cost_microusd: None,
                },
            }
        );
    }

    #[test]
    fn api_key_debug_is_redacted_and_reads_from_file() {
        let key = super::ApiKey::new("sk-secret-value").unwrap();
        assert_eq!(format!("{key:?}"), "ApiKey([REDACTED])");
        assert!(super::ApiKey::new("").is_err());
        assert!(super::ApiKey::new("has space").is_err());
        let path = std::env::temp_dir().join(format!("analyst-api-key-{}", std::process::id()));
        std::fs::write(&path, "  sk-from-file\n").unwrap();
        let loaded = super::ApiKey::read(&path).unwrap();
        drop(std::fs::remove_file(&path));
        assert_eq!(format!("{loaded:?}"), "ApiKey([REDACTED])");
    }

    #[test]
    fn endpoint_rejects_query_fragment_userinfo_brackets_and_bad_ports() {
        for good in [
            "https://api.anthropic.com",
            "https://api.openai.com:443/custom/",
            "http://127.0.0.1:8080/mcp",
            "http://[::1]:8080/mcp",
            "https://[::1]/v1",
        ] {
            assert!(super::Endpoint::parse(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "ftp://api.openai.com",
            "https://api.openai.com?a=1",
            "https://api.openai.com/v1#frag",
            "https://user:pass@api.openai.com",
            "https://api.openai.com\\evil",
            "https://api.openai.com:0",
            "https://bad]host",
            "https://bad[host",
            "https://[]",
            "https://\"bad\"",
            &format!("https://example.com/{}", "a".repeat(super::URL_BYTES_MAX)),
        ] {
            assert!(super::Endpoint::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn require_tls_fails_fast_when_ca_file_is_missing() {
        let missing = std::path::Path::new("/nonexistent/garimpo-ca-bundle.pem");
        let err = super::ApiHarness::new(
            super::Provider::OpenAi,
            crate::harness::ModelName::parse("gpt-4.1").unwrap(),
            super::Endpoint::parse("http://127.0.0.1:8080").unwrap(),
            super::ApiKey::new("sk-test").unwrap(),
            true,
            Some(missing),
        );
        assert!(err.is_err());
    }

    #[test]
    fn strip_json_fence_and_schema_validation_handle_edge_cases() {
        let schema = r#"{"type":"object","required":["summary"]}"#;
        assert_eq!(
            super::extract_json_object("```Json\n{\"summary\":\"ok\"}\n```", schema),
            Some(r#"{"summary":"ok"}"#.to_owned())
        );
        assert_eq!(
            super::extract_json_object("```\n{\"summary\":\"ok\"}\n```", schema),
            Some(r#"{"summary":"ok"}"#.to_owned())
        );
        assert_eq!(super::extract_json_object(r#"{"summary":"ok"}"#, "not-json"), None);
    }

    #[tokio::test]
    async fn malformed_tool_use_and_excess_tool_calls_fail_cleanly() {
        let mcp = MockServer::start(vec![mcp_tools_list_response()]).await;
        let provider = MockServer::start(vec![MockResponse::ok(serde_json::json!({
            "model": "claude-sonnet-4-20250514",
            "content": [{ "type": "tool_use", "name": "list_runs", "input": {} }],
            "usage": { "input_tokens": 10, "output_tokens": 5 }
        }))])
        .await;
        let harness = super::ApiHarness::new(
            super::Provider::Anthropic,
            crate::harness::ModelName::parse("claude-sonnet-4-20250514").unwrap(),
            super::Endpoint::parse(&provider.url).unwrap(),
            super::ApiKey::new("sk-ant-test").unwrap(),
            false,
            None,
        )
        .unwrap();
        let mcp_url = format!("{}/mcp", mcp.url);
        let ask = crate::harness::Ask {
            prompt: "check",
            images: &[],
            result_schema_json: r#"{"type":"object"}"#,
            mcp_url: &mcp_url,
            mcp_token: "gmcp_tok",
            turns_max: 2,
        };
        let outcome = harness.run(&ask, tokio_util::sync::CancellationToken::new()).await;
        assert!(matches!(outcome, crate::harness::Outcome::Failed { usage: Some(_) }));
        assert_eq!(mcp.requests().len(), 1);

        let too_many: Vec<serde_json::Value> = (0..=super::TOOL_CALLS_PER_TURN_MAX)
            .map(|index| {
                serde_json::json!({
                    "id": format!("call_{index}"),
                    "type": "function",
                    "function": { "name": "list_runs", "arguments": "{}" }
                })
            })
            .collect();
        let mcp_many = MockServer::start(vec![mcp_tools_list_response()]).await;
        let provider_many = MockServer::start(vec![MockResponse::ok(serde_json::json!({
            "model": "gpt-4.1",
            "choices": [{ "message": { "role": "assistant", "tool_calls": too_many } }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 5 }
        }))])
        .await;
        let openai = super::ApiHarness::new(
            super::Provider::OpenAi,
            crate::harness::ModelName::parse("gpt-4.1").unwrap(),
            super::Endpoint::parse(&provider_many.url).unwrap(),
            super::ApiKey::new("sk-test").unwrap(),
            false,
            None,
        )
        .unwrap();
        let mcp_many_url = format!("{}/mcp", mcp_many.url);
        let ask_many = crate::harness::Ask { mcp_url: &mcp_many_url, ..ask };
        let outcome_many = openai.run(&ask_many, tokio_util::sync::CancellationToken::new()).await;
        assert!(matches!(outcome_many, crate::harness::Outcome::Failed { usage: Some(_) }));
        assert_eq!(mcp_many.requests().len(), 1);
    }

    #[tokio::test]
    async fn non_object_tool_arguments_and_mcp_auth_failure_and_duplicate_tools_are_handled() {
        let dup_tools = MockResponse::ok(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "tools": [
                    {
                        "name": "list_runs",
                        "description": "first",
                        "inputSchema": { "type": "object" }
                    },
                    {
                        "name": "list_runs",
                        "description": "dup",
                        "inputSchema": { "type": "object" }
                    }
                ]
            }
        }));
        let mcp = MockServer::start(vec![
            dup_tools,
            MockResponse::status(401, Vec::new(), serde_json::json!({ "error": "revoked" })),
        ])
        .await;
        let provider = MockServer::start(vec![
            MockResponse::ok(serde_json::json!({
                "model": "gpt-4.1",
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": null,
                        "tool_calls": [{
                            "id": "call_bad_args",
                            "type": "function",
                            "function": { "name": "list_runs", "arguments": "[1,2,3]" }
                        }]
                    }
                }],
                "usage": { "prompt_tokens": 10, "completion_tokens": 5 }
            })),
            MockResponse::ok(serde_json::json!({
                "model": "gpt-4.1",
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": null,
                        "tool_calls": [{
                            "id": "call_unauth",
                            "type": "function",
                            "function": { "name": "list_runs", "arguments": "{}" }
                        }]
                    }
                }],
                "usage": { "prompt_tokens": 10, "completion_tokens": 5 }
            })),
        ])
        .await;
        let harness = super::ApiHarness::new(
            super::Provider::OpenAi,
            crate::harness::ModelName::parse("gpt-4.1").unwrap(),
            super::Endpoint::parse(&provider.url).unwrap(),
            super::ApiKey::new("sk-test").unwrap(),
            false,
            None,
        )
        .unwrap();
        let mcp_url = format!("{}/mcp", mcp.url);
        let ask = crate::harness::Ask {
            prompt: "check",
            images: &[],
            result_schema_json: r#"{"type":"object"}"#,
            mcp_url: &mcp_url,
            mcp_token: "gmcp_tok",
            turns_max: 5,
        };
        let outcome = harness.run(&ask, tokio_util::sync::CancellationToken::new()).await;
        assert!(matches!(outcome, crate::harness::Outcome::Failed { usage: Some(_) }));
        let provider_reqs = provider.requests();
        assert_eq!(provider_reqs.len(), 2);
        assert_eq!(provider_reqs[0].body["tools"].as_array().unwrap().len(), 1);
        assert_eq!(
            provider_reqs[1].body["messages"][3]["content"],
            "tool arguments must be a JSON object"
        );
        let mcp_reqs = mcp.requests();
        assert_eq!(mcp_reqs.len(), 2);
        assert_eq!(mcp_reqs[0].body["method"], "tools/list");
        assert_eq!(mcp_reqs[1].body["method"], "tools/call");
    }

    #[tokio::test]
    async fn openai_malformed_tool_arguments_empty_error_and_empty_choices() {
        let empty_error = MockResponse::ok(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "result": { "content": [], "isError": true }
        }));
        let mcp = MockServer::start(vec![mcp_tools_list_response(), empty_error]).await;
        let provider = MockServer::start(vec![
            MockResponse::ok(serde_json::json!({
                "model": "gpt-4.1",
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": null,
                        "tool_calls": [
                            {
                                "id": "call_malformed",
                                "type": "function",
                                "function": { "name": "list_runs", "arguments": "{not-json" }
                            },
                            {
                                "id": "call_empty_err",
                                "type": "function",
                                "function": { "name": "list_runs", "arguments": "" }
                            }
                        ]
                    }
                }],
                "usage": { "prompt_tokens": 20, "completion_tokens": 8 }
            })),
            MockResponse::ok(serde_json::json!({
                "model": "gpt-4.1",
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": "{\"summary\":\"recovered\"}"
                    }
                }],
                "usage": { "prompt_tokens": 30, "completion_tokens": 12 }
            })),
        ])
        .await;
        let harness = super::ApiHarness::new(
            super::Provider::OpenAi,
            crate::harness::ModelName::parse("gpt-4.1").unwrap(),
            super::Endpoint::parse(&provider.url).unwrap(),
            super::ApiKey::new("sk-test").unwrap(),
            false,
            None,
        )
        .unwrap();
        let mcp_url = format!("{}/mcp", mcp.url);
        let ask = crate::harness::Ask {
            prompt: "check",
            images: &[],
            result_schema_json: r#"{"type":"object","required":["summary"]}"#,
            mcp_url: &mcp_url,
            mcp_token: "gmcp_tok",
            turns_max: 3,
        };
        let outcome = harness.run(&ask, tokio_util::sync::CancellationToken::new()).await;
        assert_eq!(
            outcome,
            crate::harness::Outcome::Answered {
                result_json: r#"{"summary":"recovered"}"#.to_owned(),
                usage: crate::harness::Usage {
                    model: Some("gpt-4.1".to_owned()),
                    input_tokens: 50,
                    output_tokens: 20,
                    cost_microusd: None,
                },
                pause: None,
            }
        );
        let provider_reqs = provider.requests();
        assert_eq!(provider_reqs.len(), 2);
        let messages = provider_reqs[1].body["messages"].as_array().unwrap();
        assert_eq!(messages[3]["role"], "tool");
        assert_eq!(messages[3]["tool_call_id"], "call_malformed");
        assert!(
            messages[3]["content"].as_str().unwrap().starts_with("invalid tool arguments JSON: ")
        );
        assert_eq!(messages[4]["role"], "tool");
        assert_eq!(messages[4]["tool_call_id"], "call_empty_err");
        assert_eq!(messages[4]["content"], "tool returned an error");
        let mcp_reqs = mcp.requests();
        assert_eq!(mcp_reqs.len(), 2);
        assert_eq!(mcp_reqs[0].body["method"], "tools/list");
        assert_eq!(mcp_reqs[1].body["method"], "tools/call");
        assert_eq!(mcp_reqs[1].body["id"], 3);

        let mcp_empty = MockServer::start(vec![mcp_tools_list_response()]).await;
        let provider_empty = MockServer::start(vec![MockResponse::ok(serde_json::json!({
            "model": "gpt-4.1",
            "choices": [],
            "usage": { "prompt_tokens": 5, "completion_tokens": 1 }
        }))])
        .await;
        let empty_harness = super::ApiHarness::new(
            super::Provider::OpenAi,
            crate::harness::ModelName::parse("gpt-4.1").unwrap(),
            super::Endpoint::parse(&provider_empty.url).unwrap(),
            super::ApiKey::new("sk-test").unwrap(),
            false,
            None,
        )
        .unwrap();
        let mcp_empty_url = format!("{}/mcp", mcp_empty.url);
        let ask_empty = crate::harness::Ask { mcp_url: &mcp_empty_url, ..ask };
        let empty_outcome =
            empty_harness.run(&ask_empty, tokio_util::sync::CancellationToken::new()).await;
        assert_eq!(
            empty_outcome,
            crate::harness::Outcome::InvalidAnswer {
                usage: crate::harness::Usage {
                    model: Some("gpt-4.1".to_owned()),
                    input_tokens: 5,
                    output_tokens: 1,
                    cost_microusd: None,
                },
            }
        );
    }

    #[tokio::test]
    async fn max_turns_exhaustion_fails_with_accumulated_usage_for_both_providers() {
        for (provider_kind, model_name, turn_body) in [
            (
                super::Provider::Anthropic,
                "claude-sonnet-4-20250514",
                serde_json::json!({
                    "model": "claude-sonnet-4-20250514",
                    "content": [{
                        "type": "tool_use",
                        "id": "tu_loop",
                        "name": "list_runs",
                        "input": {}
                    }],
                    "usage": { "input_tokens": 15, "output_tokens": 4 }
                }),
            ),
            (
                super::Provider::OpenAi,
                "gpt-4.1",
                serde_json::json!({
                    "model": "gpt-4.1",
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": null,
                            "tool_calls": [{
                                "id": "call_loop",
                                "type": "function",
                                "function": { "name": "list_runs", "arguments": "{}" }
                            }]
                        }
                    }],
                    "usage": { "prompt_tokens": 15, "completion_tokens": 4 }
                }),
            ),
        ] {
            let mcp = MockServer::start(vec![
                mcp_tools_list_response(),
                mcp_tool_call_response(r#"{"runs":[]}"#),
                mcp_tool_call_response(r#"{"runs":[]}"#),
            ])
            .await;
            let provider = MockServer::start(vec![
                MockResponse::ok(turn_body.clone()),
                MockResponse::ok(turn_body),
            ])
            .await;
            let harness = super::ApiHarness::new(
                provider_kind,
                crate::harness::ModelName::parse(model_name).unwrap(),
                super::Endpoint::parse(&provider.url).unwrap(),
                super::ApiKey::new("sk-test").unwrap(),
                false,
                None,
            )
            .unwrap();
            let mcp_url = format!("{}/mcp", mcp.url);
            let ask = crate::harness::Ask {
                prompt: "check",
                images: &[],
                result_schema_json: r#"{"type":"object"}"#,
                mcp_url: &mcp_url,
                mcp_token: "gmcp_tok",
                turns_max: 2,
            };
            let outcome = harness.run(&ask, tokio_util::sync::CancellationToken::new()).await;
            assert_eq!(
                outcome,
                crate::harness::Outcome::Failed {
                    usage: Some(crate::harness::Usage {
                        model: Some(model_name.to_owned()),
                        input_tokens: 30,
                        output_tokens: 8,
                        cost_microusd: None,
                    }),
                }
            );
            assert_eq!(provider.requests().len(), 2);
            assert_eq!(mcp.requests().len(), 3);
        }
    }
}
