pub const CONSOLE_HEADER: &str = "x-garimpo-console";
pub const CONSOLE_HEADER_VALUE: &str = "1";
pub const PROBE_PATH: &str = "/inbox";

const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const PROBE_BODY_MAX_BYTES: usize = 64 * 1024;
const PROBE_USER_AGENT: &str = concat!("garimpo-console-probe/", env!("CARGO_PKG_VERSION"));

const _: () = assert!(!PROBE_TIMEOUT.is_zero());
const _: () = assert!(PROBE_BODY_MAX_BYTES > 0);
const _: () = assert!(matches!(PROBE_PATH.as_bytes().first(), Some(&b'/')));

#[derive(Debug)]
pub enum ProbeError {
    InvalidUrl { url: String, reason: String },
    Transport { url: String, source: crate::github::client::TransportError },
    NotFound { url: String },
    ClientError { url: String, status: http::StatusCode },
    ServerError { url: String, status: http::StatusCode },
    NotConsole { url: String, status: http::StatusCode },
}

impl std::fmt::Display for ProbeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl { url, reason } => {
                write!(formatter, "invalid console URL {url}: {reason}")
            },
            Self::Transport { url, source } => {
                write!(formatter, "console probe GET {url} failed: {source}")
            },
            Self::NotFound { url } => {
                write!(
                    formatter,
                    "console probe GET {url} returned 404 Not Found; \
                     GARIMPO_CONSOLE_URL must point to the console host, not the public site"
                )
            },
            Self::ClientError { url, status } | Self::ServerError { url, status } => {
                write!(formatter, "console probe GET {url} returned {status}")
            },
            Self::NotConsole { url, status } => {
                write!(
                    formatter,
                    "console probe GET {url} returned {status} without {CONSOLE_HEADER}: \
                     {CONSOLE_HEADER_VALUE}; GARIMPO_CONSOLE_URL must point to the console host"
                )
            },
        }
    }
}

impl std::error::Error for ProbeError {}

pub async fn verify(
    console_url: &features::console::ConsoleUrl,
    ca_cert_file: Option<&std::path::Path>,
) -> Result<(), ProbeError> {
    verify_with_timeout(console_url, ca_cert_file, PROBE_TIMEOUT).await
}

pub async fn verify_with_timeout(
    console_url: &features::console::ConsoleUrl,
    ca_cert_file: Option<&std::path::Path>,
    timeout: std::time::Duration,
) -> Result<(), ProbeError> {
    assert!(!timeout.is_zero());
    let target = console_url.inbox_probe();
    let base_url: crate::github::ApiBaseUrl = console_url
        .as_str()
        .parse()
        .map_err(|reason: String| ProbeError::InvalidUrl { url: target.clone(), reason })?;
    let transport = crate::github::client::HttpTransport::new(
        base_url,
        ca_cert_file,
        timeout,
        PROBE_BODY_MAX_BYTES,
    )
    .map_err(|source| ProbeError::Transport { url: target.clone(), source })?;
    let response = transport
        .send_for_response(crate::github::client::TransportRequest {
            method: http::Method::GET,
            path_and_query: PROBE_PATH,
            auth_header: None,
            accept: "text/html, */*;q=0.1",
            user_agent: PROBE_USER_AGENT,
            extra_headers: &[],
            json_body: None,
        })
        .await
        .map_err(|source| ProbeError::Transport { url: target.clone(), source })?;
    if response.status == http::StatusCode::NOT_FOUND {
        return Err(ProbeError::NotFound { url: target });
    }
    if response.status.is_server_error() {
        return Err(ProbeError::ServerError { url: target, status: response.status });
    }
    if !response.status.is_success() && !response.status.is_redirection() {
        return Err(ProbeError::ClientError { url: target, status: response.status });
    }
    let marker = response.headers.get(CONSOLE_HEADER).and_then(|value| value.to_str().ok());
    if marker != Some(CONSOLE_HEADER_VALUE) {
        return Err(ProbeError::NotConsole { url: target, status: response.status });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    async fn spawn_once(
        response: &'static str,
    ) -> (features::console::ConsoleUrl, tokio::sync::oneshot::Receiver<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (path_tx, path_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = [0_u8; 2048];
            let read = stream.read(&mut buffer).await.unwrap();
            let first_line = String::from_utf8_lossy(&buffer[..read])
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned();
            let _ = path_tx.send(first_line);
            stream.write_all(response.as_bytes()).await.unwrap();
            let _ = stream.shutdown().await;
        });
        let url = features::console::ConsoleUrl::parse(&format!("http://{addr}")).unwrap();
        (url, path_rx)
    }

    #[tokio::test]
    async fn accepts_200_with_console_marker() {
        let (url, request_rx) =
            spawn_once("HTTP/1.1 200 OK\r\nx-garimpo-console: 1\r\nContent-Length: 2\r\n\r\nok")
                .await;
        super::verify(&url, None).await.unwrap();
        let request_line = request_rx.await.unwrap();
        assert!(request_line.starts_with("GET /inbox HTTP/1.1"), "{request_line}");
    }

    #[tokio::test]
    async fn accepts_303_login_redirect_with_console_marker() {
        let (url, _request_rx) = spawn_once(
            "HTTP/1.1 303 See Other\r\nlocation: /login?next=%2Finbox\r\n\
             x-garimpo-console: 1\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        super::verify(&url, None).await.unwrap();
    }

    #[tokio::test]
    async fn rejects_404_not_found() {
        let (url, _request_rx) = spawn_once(
            "HTTP/1.1 404 Not Found\r\nx-garimpo-console: 1\r\nContent-Length: 9\r\n\r\nnot found",
        )
        .await;
        let error = super::verify(&url, None).await.unwrap_err();
        assert!(matches!(error, super::ProbeError::NotFound { .. }), "{error}");
    }

    #[tokio::test]
    async fn rejects_public_landing_site_without_console_marker() {
        let (url, _request_rx) = spawn_once(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 13\r\n\r\n<h1>Home</h1>",
        )
        .await;
        let error = super::verify(&url, None).await.unwrap_err();
        assert!(matches!(error, super::ProbeError::NotConsole { .. }), "{error}");
    }

    #[tokio::test]
    async fn rejects_4xx_client_error_even_with_console_marker() {
        let (url, _request_rx) = spawn_once(
            "HTTP/1.1 403 Forbidden\r\nx-garimpo-console: 1\r\nContent-Length: 9\r\n\r\nforbidden",
        )
        .await;
        let error = super::verify(&url, None).await.unwrap_err();
        assert!(matches!(error, super::ProbeError::ClientError { .. }), "{error}");
    }

    #[tokio::test]
    async fn rejects_5xx_server_error() {
        let (url, _request_rx) = spawn_once(
            "HTTP/1.1 502 Bad Gateway\r\nx-garimpo-console: 1\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        let error = super::verify(&url, None).await.unwrap_err();
        assert!(matches!(error, super::ProbeError::ServerError { .. }), "{error}");
    }

    #[tokio::test]
    async fn rejects_unreachable_host() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let url = features::console::ConsoleUrl::parse(&format!("http://{addr}")).unwrap();
        let error = super::verify_with_timeout(&url, None, std::time::Duration::from_millis(500))
            .await
            .unwrap_err();
        assert!(matches!(error, super::ProbeError::Transport { .. }), "{error}");
    }
}
