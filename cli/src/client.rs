const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(30);

pub type ControlClient = crate::proto::control_service_client::ControlServiceClient<
    tonic::service::interceptor::InterceptedService<tonic::transport::Channel, BearerInterceptor>,
>;

#[derive(Clone)]
pub struct BearerInterceptor {
    header: tonic::metadata::AsciiMetadataValue,
}

impl BearerInterceptor {
    pub fn new(token: Option<&str>) -> Result<Self, ClientError> {
        let token = token.ok_or(ClientError::MissingSession)?;
        let mut header = tonic::metadata::MetadataValue::try_from(format!("Bearer {token}"))
            .map_err(|_| ClientError::InvalidBearerHeader)?;
        header.set_sensitive(true);
        Ok(Self { header })
    }
}

impl tonic::service::Interceptor for BearerInterceptor {
    fn call(
        &mut self,
        mut request: tonic::Request<()>,
    ) -> Result<tonic::Request<()>, tonic::Status> {
        request.metadata_mut().insert("authorization", self.header.clone());
        Ok(request)
    }
}

#[derive(Debug)]
pub enum ClientError {
    InvalidEndpoint(String, tonic::transport::Error),
    Connect(String, tonic::transport::Error),
    MissingSession,
    InvalidBearerHeader,
    Certificate(std::io::Error),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidEndpoint(server, error) => {
                write!(f, "invalid gRPC endpoint {server:?}: {error}")
            },
            Self::Connect(server, error) => {
                write!(f, "failed to connect to ControlService at {server}: {error}")
            },
            Self::Certificate(error) => write!(f, "cannot load TLS CA bundle: {error}"),
            Self::MissingSession => f.write_str(
                "missing admin session. Sign in to the web app and supply the garimpo_session \
                 cookie with --token-file or GARIMPO_TOKEN",
            ),
            Self::InvalidBearerHeader => {
                f.write_str("bearer token could not be encoded as ASCII gRPC metadata")
            },
        }
    }
}

impl std::error::Error for ClientError {}

pub async fn connect(
    connection: &crate::config::ResolvedConnection,
) -> Result<ControlClient, ClientError> {
    let interceptor = BearerInterceptor::new(connection.bearer_token.as_deref())?;
    let mut endpoint = tonic::transport::Endpoint::from(connection.server.clone())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(std::time::Duration::from_secs(60))
        .http2_keep_alive_interval(KEEPALIVE)
        .keep_alive_while_idle(true);

    if connection.server.scheme_str() == Some("https") {
        let path = connection
            .ca_file
            .as_deref()
            .or_else(|| {
                [
                    "/etc/ssl/certs/ca-certificates.crt",
                    "/etc/ssl/certs/ca-bundle.crt",
                    "/etc/pki/tls/certs/ca-bundle.crt",
                    "/etc/ssl/cert.pem",
                ]
                .into_iter()
                .map(std::path::Path::new)
                .find(|path| path.is_file())
            })
            .ok_or_else(|| ClientError::Certificate(std::io::Error::other("set SSL_CERT_FILE")))?;
        let pem =
            crate::config::read_text(path, 4 * 1024 * 1024).map_err(ClientError::Certificate)?;
        let tls = tonic::transport::ClientTlsConfig::new()
            .ca_certificate(tonic::transport::Certificate::from_pem(pem));
        endpoint = endpoint
            .tls_config(tls)
            .map_err(|error| ClientError::InvalidEndpoint(connection.server.to_string(), error))?;
    }

    let channel = endpoint
        .connect()
        .await
        .map_err(|error| ClientError::Connect(connection.server.to_string(), error))?;

    Ok(crate::proto::control_service_client::ControlServiceClient::with_interceptor(
        channel,
        interceptor,
    )
    .max_decoding_message_size(8 * 1024 * 1024))
}
