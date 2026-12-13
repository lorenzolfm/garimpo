use http_body_util::BodyExt as _;
use rustls_pki_types::pem::PemObject as _;

pub const DEFAULT_API_BASE_URL: &str = "https://api.github.com";

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4);
const TOKEN_CACHE_TTL: std::time::Duration = std::time::Duration::from_mins(50);
const RESPONSE_BODY_MAX_BYTES: usize = 1024 * 1024;
const ERROR_BODY_SNIPPET_MAX_BYTES: usize = 512;
const CA_CERT_PEM_BYTES_MAX: usize = 4 * 1024 * 1024;
const CA_BUNDLE_CANDIDATES: &[&str] = &[
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/ssl/certs/ca-bundle.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/cert.pem",
];
const USER_AGENT: &str = "garimpo";
const GITHUB_API_VERSION: &str = "2022-11-28";
const GITHUB_ACCEPT: &str = "application/vnd.github+json";

const _: () =
    assert!(REQUEST_TIMEOUT.as_secs() * 2 < database::queries::outbox::HANDLING_MAX.as_secs());
const _: () = assert!(RESPONSE_BODY_MAX_BYTES > 0);
const _: () = assert!(TOKEN_CACHE_TTL.as_secs() > 0);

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
        let (scheme, rest) = if let Some(rest) = trimmed.strip_prefix("https://") {
            (Scheme::Https, rest)
        } else if let Some(rest) = trimmed.strip_prefix("http://") {
            (Scheme::Http, rest)
        } else {
            return Err("must start with https:// or http://".to_owned());
        };
        if rest.contains('?') || rest.contains('#') || rest.contains('@') {
            return Err("must not contain query, fragment, or userinfo".to_owned());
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
        Ok(Self { scheme, host, port, base_path, authority: canonical_authority })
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
pub enum GithubError {
    Jwt(crate::github::jwt::JwtError),
    TlsConfig(String),
    Transport(String),
    Timeout,
    HttpStatus { status: u16, body: String },
    InvalidResponse(String),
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
        }
    }
}

impl std::error::Error for GithubError {}

impl From<crate::github::jwt::JwtError> for GithubError {
    fn from(error: crate::github::jwt::JwtError) -> Self {
        Self::Jwt(error)
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CheckRunOutput {
    pub title: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CreateCheckRunRequest {
    pub name: String,
    pub head_sha: String,
    pub external_id: String,
    pub details_url: String,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<&'static str>,
    pub output: CheckRunOutput,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct UpdateCheckRunRequest {
    pub details_url: String,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<&'static str>,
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

struct CachedToken {
    token: zeroize::Zeroizing<String>,
    expires_at: tokio::time::Instant,
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Clone)]
pub struct Client {
    app_id: database::types::PositiveBigint,
    private_key: crate::github::jwt::AppPrivateKey,
    api_base: ApiBaseUrl,
    details_base_url: DetailsBaseUrl,
    tls: Option<std::sync::Arc<rustls::ClientConfig>>,
    request_timeout: std::time::Duration,
    check_tokens: std::sync::Arc<tokio::sync::Mutex<std::collections::BTreeMap<i64, CachedToken>>>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GithubClient")
            .field("app_id", &*self.app_id)
            .field("api_base", &self.api_base)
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
        let tls = match api_base.scheme {
            Scheme::Http => None,
            Scheme::Https => Some(std::sync::Arc::new(load_tls_config(ca_cert_file)?)),
        };
        Ok(Self {
            app_id,
            private_key,
            api_base,
            details_base_url,
            tls,
            request_timeout: REQUEST_TIMEOUT,
            check_tokens: std::sync::Arc::new(tokio::sync::Mutex::new(
                std::collections::BTreeMap::new(),
            )),
        })
    }

    #[must_use]
    pub const fn details_base_url(&self) -> &DetailsBaseUrl {
        &self.details_base_url
    }

    pub async fn mint_clone_token(
        &self,
        installation_id: database::types::PositiveBigint,
        repository: &str,
    ) -> Result<zeroize::Zeroizing<String>, GithubError> {
        let jwt = self.private_key.sign_jwt_now(self.app_id)?;
        let path = format!("/app/installations/{}/access_tokens", *installation_id);
        let body = serde_json::json!({
            "repositories": [repository],
            "permissions": {
                "contents": "read"
            }
        });
        let response: AccessTokenResponse =
            self.send_json(http::Method::POST, &path, jwt.as_str(), &body).await?;
        let token = zeroize::Zeroizing::new(response.token);
        if token.is_empty() {
            return Err(GithubError::InvalidResponse(
                "installation access token response had empty token".to_owned(),
            ));
        }
        Ok(token)
    }

    pub async fn create_check_run(
        &self,
        installation_id: database::types::PositiveBigint,
        owner: &str,
        repo: &str,
        payload: &CreateCheckRunRequest,
    ) -> Result<database::types::PositiveBigint, GithubError> {
        let path = format!("/repos/{owner}/{repo}/check-runs");
        let response: CheckRunResponse = self
            .send_with_installation_token(installation_id, http::Method::POST, &path, payload)
            .await?;
        database::types::PositiveBigint::try_from(response.id).map_err(|_| {
            GithubError::InvalidResponse(format!("check run id {} is not positive", response.id))
        })
    }

    pub async fn update_check_run(
        &self,
        installation_id: database::types::PositiveBigint,
        owner: &str,
        repo: &str,
        check_run_id: database::types::PositiveBigint,
        payload: &UpdateCheckRunRequest,
    ) -> Result<(), GithubError> {
        let path = format!("/repos/{owner}/{repo}/check-runs/{}", *check_run_id);
        let updated: CheckRunResponse = self
            .send_with_installation_token(installation_id, http::Method::PATCH, &path, payload)
            .await?;
        if updated.id != *check_run_id {
            return Err(GithubError::InvalidResponse(format!(
                "updated check run id {} did not match {}",
                updated.id, *check_run_id
            )));
        }
        Ok(())
    }

    async fn send_with_installation_token<Req, Resp>(
        &self,
        installation_id: database::types::PositiveBigint,
        method: http::Method,
        path: &str,
        payload: &Req,
    ) -> Result<Resp, GithubError>
    where
        Req: serde::Serialize,
        Resp: serde::de::DeserializeOwned,
    {
        let token = self.get_or_mint_checks_token(installation_id).await?;
        match self.send_json(method.clone(), path, token.as_str(), payload).await {
            Ok(response) => Ok(response),
            Err(GithubError::HttpStatus { status: 401, .. }) => {
                self.evict_cached_token(installation_id).await;
                let fresh = self.get_or_mint_checks_token(installation_id).await?;
                self.send_json(method, path, fresh.as_str(), payload).await
            },
            Err(error) => Err(error),
        }
    }

    async fn get_or_mint_checks_token(
        &self,
        installation_id: database::types::PositiveBigint,
    ) -> Result<zeroize::Zeroizing<String>, GithubError> {
        let now = tokio::time::Instant::now();
        {
            let guard = self.check_tokens.lock().await;
            if let Some(entry) = guard.get(&*installation_id)
                && entry.expires_at > now
            {
                return Ok(entry.token.clone());
            }
        }
        let jwt = self.private_key.sign_jwt_now(self.app_id)?;
        let path = format!("/app/installations/{}/access_tokens", *installation_id);
        let body = serde_json::json!({
            "permissions": {
                "checks": "write"
            }
        });
        let response: AccessTokenResponse =
            self.send_json(http::Method::POST, &path, jwt.as_str(), &body).await?;
        let token = zeroize::Zeroizing::new(response.token);
        if token.is_empty() {
            return Err(GithubError::InvalidResponse(
                "installation access token response had empty token".to_owned(),
            ));
        }
        let mut guard = self.check_tokens.lock().await;
        guard.insert(
            *installation_id,
            CachedToken { token: token.clone(), expires_at: now + TOKEN_CACHE_TTL },
        );
        Ok(token)
    }

    async fn evict_cached_token(&self, installation_id: database::types::PositiveBigint) {
        let mut guard = self.check_tokens.lock().await;
        drop(guard.remove(&*installation_id));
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
        let encoded = serde_json::to_vec(payload)
            .map_err(|error| GithubError::Transport(format!("JSON encode failed: {error}")))?;
        let uri_path = self.api_base.full_path(path);
        let auth_header = zeroize::Zeroizing::new(format!("Bearer {bearer}"));
        let request = http::Request::builder()
            .method(method)
            .uri(&uri_path)
            .header(http::header::HOST, &self.api_base.authority)
            .header(http::header::AUTHORIZATION, auth_header.as_str())
            .header(http::header::ACCEPT, GITHUB_ACCEPT)
            .header(http::header::USER_AGENT, USER_AGENT)
            .header(http::header::CONTENT_TYPE, "application/json")
            .header("x-github-api-version", GITHUB_API_VERSION)
            .body(http_body_util::Full::new(bytes::Bytes::from(encoded)))
            .map_err(|error| GithubError::Transport(format!("request build failed: {error}")))?;
        drop(auth_header);

        let (status, body) = tokio::time::timeout(self.request_timeout, self.execute(request))
            .await
            .map_err(|_| GithubError::Timeout)??;

        if !status.is_success() {
            let snippet = truncate_snippet(&body, ERROR_BODY_SNIPPET_MAX_BYTES);
            return Err(GithubError::HttpStatus { status: status.as_u16(), body: snippet });
        }

        serde_json::from_slice(&body)
            .map_err(|error| GithubError::InvalidResponse(format!("JSON decode failed: {error}")))
    }

    async fn execute(
        &self,
        request: http::Request<http_body_util::Full<bytes::Bytes>>,
    ) -> Result<(http::StatusCode, Vec<u8>), GithubError> {
        let connect_host =
            self.api_base.host.trim_start_matches('[').trim_end_matches(']').to_owned();
        let tcp = tokio::net::TcpStream::connect((connect_host.as_str(), self.api_base.port))
            .await
            .map_err(|error| GithubError::Transport(format!("connect failed: {error}")))?;
        drop(tcp.set_nodelay(true));

        let (response, driver) = if let Some(tls_config) = self.tls.as_ref() {
            let server_name = rustls_pki_types::ServerName::try_from(connect_host)
                .map_err(|error| GithubError::TlsConfig(format!("invalid host: {error}")))?;
            let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::clone(tls_config));
            let tls_stream = connector
                .connect(server_name, tcp)
                .await
                .map_err(|error| GithubError::Transport(format!("TLS handshake: {error}")))?;
            let io = hyper_util::rt::TokioIo::new(tls_stream);
            let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
                .await
                .map_err(|error| GithubError::Transport(format!("HTTP handshake: {error}")))?;
            let driver = AbortOnDrop(tokio::spawn(async move {
                drop(conn.await);
            }));
            let response = sender
                .send_request(request)
                .await
                .map_err(|error| GithubError::Transport(format!("HTTP send: {error}")))?;
            (response, driver)
        } else {
            let io = hyper_util::rt::TokioIo::new(tcp);
            let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
                .await
                .map_err(|error| GithubError::Transport(format!("HTTP handshake: {error}")))?;
            let driver = AbortOnDrop(tokio::spawn(async move {
                drop(conn.await);
            }));
            let response = sender
                .send_request(request)
                .await
                .map_err(|error| GithubError::Transport(format!("HTTP send: {error}")))?;
            (response, driver)
        };

        let status = response.status();
        let mut body = Vec::new();
        let mut incoming = response.into_body();
        while let Some(frame) = incoming
            .frame()
            .await
            .transpose()
            .map_err(|error| GithubError::Transport(format!("body read: {error}")))?
        {
            if let Some(chunk) = frame.data_ref() {
                if body.len().saturating_add(chunk.len()) > RESPONSE_BODY_MAX_BYTES {
                    return Err(GithubError::InvalidResponse(format!(
                        "response body exceeded {RESPONSE_BODY_MAX_BYTES} bytes"
                    )));
                }
                body.extend_from_slice(chunk);
            }
        }
        drop(driver);
        Ok((status, body))
    }
}

impl features::github::CloneTokenMinter for Client {
    fn mint_clone_token<'a>(
        &'a self,
        installation_id: database::types::PositiveBigint,
        repository: &'a str,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<zeroize::Zeroizing<String>, features::github::CloneTokenError>,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            self.mint_clone_token(installation_id, repository)
                .await
                .map_err(|error| features::github::CloneTokenError::new(error.to_string()))
        })
    }
}

fn load_tls_config(
    ca_cert_file: Option<&std::path::Path>,
) -> Result<rustls::ClientConfig, GithubError> {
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
            GithubError::TlsConfig("no CA certificate bundle found; set SSL_CERT_FILE".to_owned())
        })?
    };

    let mut roots = rustls::RootCertStore::empty();
    let mut added: usize = 0;
    for parsed in rustls_pki_types::CertificateDer::pem_slice_iter(&pem_bytes) {
        let cert = parsed.map_err(|error| {
            GithubError::TlsConfig(format!("failed to parse CA certificate PEM: {error}"))
        })?;
        roots
            .add(cert)
            .map_err(|error| GithubError::TlsConfig(format!("invalid CA certificate: {error}")))?;
        added += 1;
    }
    if added == 0 {
        return Err(GithubError::TlsConfig(
            "CA certificate bundle contained zero certificates".to_owned(),
        ));
    }
    #[expect(deprecated, reason = "ring builds with stdenv.cc in Nix without cmake")]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| GithubError::TlsConfig(format!("TLS protocol setup: {error}")))?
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

fn read_ca_file(path: &std::path::Path) -> Result<Vec<u8>, GithubError> {
    use std::io::Read as _;

    let file = std::fs::File::open(path).map_err(|error| {
        GithubError::TlsConfig(format!("cannot open CA bundle {}: {error}", path.display()))
    })?;
    let limit = u64::try_from(CA_CERT_PEM_BYTES_MAX + 1)
        .unwrap_or_else(|_| unreachable!("CA_CERT_PEM_BYTES_MAX fits in u64"));
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).map_err(|error| {
        GithubError::TlsConfig(format!("cannot read CA bundle {}: {error}", path.display()))
    })?;
    if bytes.len() > CA_CERT_PEM_BYTES_MAX {
        return Err(GithubError::TlsConfig(format!(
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
