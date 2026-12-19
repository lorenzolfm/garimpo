use std::io::Read as _;

pub const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
pub const RESPONSE_BYTES_MAX: usize = sentinel::sources::BODY_BYTES_MAX;
pub const TOKEN_FILE_BYTES_MAX: usize = 64 * 1024;
pub const ERROR_EXCERPT_CHARS: usize = 512;
pub const REDACTED: &str = "[REDACTED]";
pub const USER_AGENT: &str = concat!("garimpo-sentinel/", env!("CARGO_PKG_VERSION"));

const _: () = assert!(!TIMEOUT.is_zero());

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub timeout: std::time::Duration,
    pub response_bytes_max: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { timeout: TIMEOUT, response_bytes_max: RESPONSE_BYTES_MAX }
    }
}

#[derive(Debug)]
pub enum Error {
    Url { url: String, reason: String },
    Token { reason: String },
    Transport(crate::github::client::TransportError),
    Status { status: http::StatusCode, path: String, excerpt: String },
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Url { url, reason } => write!(formatter, "{url:?}: {reason}"),
            Self::Token { reason } => write!(formatter, "token: {reason}"),
            Self::Transport(error) => write!(formatter, "{error}"),
            Self::Status { status, path, excerpt } => {
                write!(formatter, "{path}: {status}: {excerpt}")
            },
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::github::client::TransportError> for Error {
    fn from(error: crate::github::client::TransportError) -> Self {
        Self::Transport(error)
    }
}

pub struct Token(zeroize::Zeroizing<String>);

impl Token {
    pub fn read(path: &std::path::Path) -> Result<Self, Error> {
        let mut file = std::fs::File::open(path)
            .map_err(|error| Error::Token { reason: format!("{}: {error}", path.display()) })?;
        let mut bytes = zeroize::Zeroizing::new(vec![0_u8; TOKEN_FILE_BYTES_MAX + 1]);
        let capacity = bytes.capacity();
        let mut len = 0_usize;
        while len < bytes.len() {
            match file.read(&mut bytes[len..]) {
                Ok(0) => break,
                Ok(read) => len += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {},
                Err(error) => {
                    return Err(Error::Token { reason: format!("{}: {error}", path.display()) });
                },
            }
        }
        assert_eq!(bytes.capacity(), capacity);
        if len > TOKEN_FILE_BYTES_MAX {
            return Err(Error::Token {
                reason: format!("{}: over {TOKEN_FILE_BYTES_MAX} bytes", path.display()),
            });
        }
        let text = std::str::from_utf8(&bytes[..len])
            .map_err(|_| Error::Token { reason: format!("{}: not UTF-8", path.display()) })?;
        Self::new(text.trim())
    }

    pub fn new(value: &str) -> Result<Self, Error> {
        if value.is_empty() {
            return Err(Error::Token { reason: "empty".to_owned() });
        }
        if value.len() > TOKEN_FILE_BYTES_MAX {
            return Err(Error::Token { reason: format!("over {TOKEN_FILE_BYTES_MAX} bytes") });
        }
        if !value.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(Error::Token {
                reason: "holds whitespace, control or non-ASCII characters".to_owned(),
            });
        }
        let bearer = zeroize::Zeroizing::new(format!("Bearer {value}"));
        if http::HeaderValue::from_str(&bearer).is_err()
            || http::HeaderValue::from_str(value).is_err()
        {
            return Err(Error::Token { reason: "is not a valid header value".to_owned() });
        }
        Ok(Self(zeroize::Zeroizing::new(value.to_owned())))
    }

    fn redact(&self, text: &str) -> String {
        text.replace(self.0.as_str(), REDACTED)
    }

    fn bearer_header(&self) -> (http::HeaderName, http::HeaderValue) {
        let formatted = zeroize::Zeroizing::new(format!("Bearer {}", self.0.as_str()));
        let mut value = http::HeaderValue::from_str(&formatted)
            .unwrap_or_else(|_| unreachable!("Token::new verified the Authorization header"));
        value.set_sensitive(true);
        (http::header::AUTHORIZATION, value)
    }

    fn named_header(&self, name: http::HeaderName) -> (http::HeaderName, http::HeaderValue) {
        let mut value = http::HeaderValue::from_str(&self.0)
            .unwrap_or_else(|_| unreachable!("Token::new verified the raw header value"));
        value.set_sensitive(true);
        (name, value)
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Token([REDACTED])")
    }
}

pub fn parse_endpoint(url: &str) -> Result<crate::github::client::ApiBaseUrl, Error> {
    url.parse().map_err(|reason| Error::Url { url: url.to_owned(), reason })
}

pub struct Response {
    pub status: http::StatusCode,
    pub body: bytes::Bytes,
}

#[derive(Debug, Clone)]
enum AuthHeader {
    Bearer,
    Raw(http::HeaderName),
}

#[derive(Clone)]
pub struct Client {
    transport: crate::github::client::HttpTransport,
    token: std::sync::Arc<Token>,
    auth_header: AuthHeader,
    accept: &'static str,
    extra: std::sync::Arc<Vec<(http::HeaderName, http::HeaderValue)>>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Client")
            .field("endpoint", self.transport.base_url())
            .field("token", self.token.as_ref())
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn new(
        endpoint: crate::github::client::ApiBaseUrl,
        ca_cert_file: Option<&std::path::Path>,
        token: Token,
        accept: &'static str,
    ) -> Result<Self, Error> {
        let mut tls = crate::github::client::SharedTls::new(ca_cert_file);
        Self::new_with_tls(endpoint, &mut tls, token, accept)
    }

    pub fn new_with_tls(
        endpoint: crate::github::client::ApiBaseUrl,
        tls: &mut crate::github::client::SharedTls,
        token: Token,
        accept: &'static str,
    ) -> Result<Self, Error> {
        Self::bounded(endpoint, tls, token, accept, Limits::default())
    }

    pub fn bounded(
        endpoint: crate::github::client::ApiBaseUrl,
        tls: &mut crate::github::client::SharedTls,
        token: Token,
        accept: &'static str,
        limits: Limits,
    ) -> Result<Self, Error> {
        let transport = crate::github::client::HttpTransport::new_with_tls(
            endpoint,
            tls,
            limits.timeout,
            limits.response_bytes_max,
        )?;
        Ok(Self {
            transport,
            token: std::sync::Arc::new(token),
            auth_header: AuthHeader::Bearer,
            accept,
            extra: std::sync::Arc::new(Vec::new()),
        })
    }

    #[must_use]
    pub fn with_auth_header(mut self, name: &'static str) -> Self {
        self.auth_header = AuthHeader::Raw(http::HeaderName::from_static(name));
        self
    }

    #[must_use]
    pub fn with_header(mut self, name: &'static str, value: &'static str) -> Self {
        std::sync::Arc::make_mut(&mut self.extra)
            .push((http::HeaderName::from_static(name), http::HeaderValue::from_static(value)));
        self
    }

    #[must_use]
    pub fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.transport = self.transport.with_timeout(timeout);
        self
    }

    #[must_use]
    pub fn private_hosts_only(mut self) -> Self {
        self.transport = self.transport.private_hosts_only();
        self
    }

    #[must_use]
    pub fn redact(&self, text: &str) -> String {
        self.token.redact(text)
    }

    pub async fn get_without_token(&self, path_and_query: &str) -> Result<Response, Error> {
        self.exchange(http::Method::GET, path_and_query, None, None).await
    }

    pub async fn get(&self, path_and_query: &str) -> Result<Response, Error> {
        self.send(http::Method::GET, path_and_query, None).await
    }

    pub async fn json(
        &self,
        method: http::Method,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<Response, Error> {
        let bytes = serde_json::to_vec(body).map_err(|error| {
            Error::Transport(crate::github::client::TransportError::Transport(format!(
                "JSON encode failed: {error}"
            )))
        })?;
        self.send(method, path, Some(bytes)).await
    }

    pub async fn send(
        &self,
        method: http::Method,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Response, Error> {
        let auth_header = match &self.auth_header {
            AuthHeader::Raw(name) => self.token.named_header(name.clone()),
            AuthHeader::Bearer => self.token.bearer_header(),
        };
        self.exchange(method, path_and_query, Some(auth_header), body).await
    }

    async fn exchange(
        &self,
        method: http::Method,
        path_and_query: &str,
        auth_header: Option<(http::HeaderName, http::HeaderValue)>,
        body: Option<Vec<u8>>,
    ) -> Result<Response, Error> {
        assert!(path_and_query.starts_with('/'));
        let (status, response_body) = self
            .transport
            .send(crate::github::client::TransportRequest {
                method,
                path_and_query,
                auth_header,
                accept: self.accept,
                user_agent: USER_AGENT,
                extra_headers: self.extra.as_slice(),
                json_body: body.map(bytes::Bytes::from),
            })
            .await?;
        if !status.is_success() {
            let text = String::from_utf8_lossy(&response_body);
            return Err(Error::Status {
                status,
                path: path_only(path_and_query).to_owned(),
                excerpt: sentinel::finding::one_line(&self.redact(&text), ERROR_EXCERPT_CHARS),
            });
        }
        Ok(Response { status, body: response_body })
    }
}

fn path_only(path_and_query: &str) -> &str {
    path_and_query.split_once('?').map_or(path_and_query, |(path, _)| path)
}

#[must_use]
pub fn query(pairs: &[(&str, &str)]) -> String {
    let encoded: Vec<String> = pairs
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                sentinel::render::percent_encode(key),
                sentinel::render::percent_encode(value)
            )
        })
        .collect();
    encoded.join("&")
}
