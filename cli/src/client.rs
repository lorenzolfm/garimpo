const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(30);

pub type ControlClient = crate::proto::control_service_client::ControlServiceClient<
    tonic::service::interceptor::InterceptedService<tonic::transport::Channel, BearerInterceptor>,
>;

#[derive(Clone)]
pub struct BearerInterceptor {
    header: Option<tonic::metadata::MetadataValue<tonic::metadata::Ascii>>,
}

impl BearerInterceptor {
    pub fn new(token: Option<&str>) -> Result<Self, ClientError> {
        let header = match token {
            Some(token) => {
                let raw = format!("Bearer {token}");
                let value = tonic::metadata::MetadataValue::try_from(raw)
                    .map_err(|_| ClientError::InvalidBearerHeader)?;
                Some(value)
            },
            None => None,
        };
        Ok(Self { header })
    }
}

impl tonic::service::Interceptor for BearerInterceptor {
    fn call(
        &mut self,
        mut request: tonic::Request<()>,
    ) -> Result<tonic::Request<()>, tonic::Status> {
        if let Some(value) = self.header.as_ref() {
            request.metadata_mut().insert("authorization", value.clone());
        }
        Ok(request)
    }
}

#[derive(Debug)]
pub enum ClientError {
    InvalidEndpoint(String, tonic::transport::Error),
    Connect(String, tonic::transport::Error),
    InvalidBearerHeader,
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
    let endpoint = tonic::transport::Endpoint::from_shared(connection.server.clone())
        .map_err(|error| ClientError::InvalidEndpoint(connection.server.clone(), error))?
        .connect_timeout(CONNECT_TIMEOUT)
        .http2_keep_alive_interval(KEEPALIVE)
        .keep_alive_while_idle(true);

    let channel = endpoint
        .connect()
        .await
        .map_err(|error| ClientError::Connect(connection.server.clone(), error))?;

    let interceptor = BearerInterceptor::new(connection.bearer_token.as_deref())?;
    Ok(crate::proto::control_service_client::ControlServiceClient::with_interceptor(
        channel,
        interceptor,
    ))
}
