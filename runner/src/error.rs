#[derive(Debug)]
pub enum RunnerError {
    InvalidSpec { field: &'static str, reason: String },
    InvalidConfig { field: &'static str, reason: String },
    InvalidHandle { raw: String, reason: &'static str },
    CapacityExceeded { active: u32, max: u32 },
    AlreadyExists { handle: String },
    NotFound { handle: String },
    MissingImage { image: String },
    Io { context: &'static str, source: std::io::Error },
    Http { context: &'static str, message: String },
    JobRefused { status: u16, reason: String, message: String },
    KubernetesApi { status: u16, reason: String, message: String },
    Tls { message: String },
    Parse { context: &'static str, message: String },
}

impl RunnerError {
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Http { .. } => true,
            Self::KubernetesApi { status, .. } => matches!(status, 429 | 500..=599),
            Self::Io { source, .. } => is_connection_failure(source.kind()),
            Self::InvalidSpec { .. }
            | Self::InvalidConfig { .. }
            | Self::InvalidHandle { .. }
            | Self::CapacityExceeded { .. }
            | Self::AlreadyExists { .. }
            | Self::NotFound { .. }
            | Self::MissingImage { .. }
            | Self::JobRefused { .. }
            | Self::Tls { .. }
            | Self::Parse { .. } => false,
        }
    }
}

const fn is_connection_failure(kind: std::io::ErrorKind) -> bool {
    matches!(
        kind,
        std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::NotConnected
            | std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::UnexpectedEof
            | std::io::ErrorKind::HostUnreachable
            | std::io::ErrorKind::NetworkUnreachable
            | std::io::ErrorKind::NetworkDown
    )
}

impl std::fmt::Display for RunnerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSpec { field, reason } => {
                write!(formatter, "invalid run spec field {field}: {reason}")
            },
            Self::InvalidConfig { field, reason } => {
                write!(formatter, "invalid runner config field {field}: {reason}")
            },
            Self::InvalidHandle { raw, reason } => {
                write!(formatter, "invalid job handle '{raw}': {reason}")
            },
            Self::CapacityExceeded { active, max } => {
                write!(formatter, "runner capacity exceeded: {active}/{max} jobs active")
            },
            Self::AlreadyExists { handle } => {
                write!(formatter, "job handle '{handle}' already exists")
            },
            Self::NotFound { handle } => {
                write!(formatter, "job handle '{handle}' was not found")
            },
            Self::MissingImage { image } => {
                write!(formatter, "image '{image}' is not on this machine yet")
            },
            Self::Io { context, source } => {
                write!(formatter, "{context}: {source}")
            },
            Self::Http { context, message } => {
                write!(formatter, "{context}: {message}")
            },
            Self::JobRefused { status, reason, message } => {
                write!(formatter, "kubernetes refused batch job ({status} {reason}): {message}")
            },
            Self::KubernetesApi { status, reason, message } => {
                write!(formatter, "kubernetes api error {status} ({reason}): {message}")
            },
            Self::Tls { message } => {
                write!(formatter, "kubernetes tls configuration error: {message}")
            },
            Self::Parse { context, message } => {
                write!(formatter, "failed to parse {context}: {message}")
            },
        }
    }
}

impl std::error::Error for RunnerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::InvalidSpec { .. }
            | Self::InvalidConfig { .. }
            | Self::InvalidHandle { .. }
            | Self::CapacityExceeded { .. }
            | Self::AlreadyExists { .. }
            | Self::NotFound { .. }
            | Self::MissingImage { .. }
            | Self::Http { .. }
            | Self::JobRefused { .. }
            | Self::KubernetesApi { .. }
            | Self::Tls { .. }
            | Self::Parse { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn error_source_exposes_underlying_io_error_only() {
        let io_err = crate::error::RunnerError::Io {
            context: "open file",
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "missing file"),
        };
        let source = std::error::Error::source(&io_err).unwrap();
        assert!(source.to_string().contains("missing file"));

        let not_found = crate::error::RunnerError::NotFound { handle: "garimpo-1".to_owned() };
        assert!(std::error::Error::source(&not_found).is_none());
    }

    #[test]
    fn only_connection_failures_throttling_and_server_errors_are_transient() {
        let api = |status| crate::error::RunnerError::KubernetesApi {
            status,
            reason: String::new(),
            message: String::new(),
        };
        for status in [429, 500, 503, 599] {
            assert!(api(status).is_transient(), "{status}");
        }
        for status in [400, 401, 403, 404, 428, 430, 499, 600] {
            assert!(!api(status).is_transient(), "{status}");
        }

        let io = |kind| crate::error::RunnerError::Io {
            context: "connect",
            source: std::io::Error::from(kind),
        };
        for kind in [
            std::io::ErrorKind::TimedOut,
            std::io::ErrorKind::ConnectionRefused,
            std::io::ErrorKind::ConnectionReset,
            std::io::ErrorKind::UnexpectedEof,
        ] {
            assert!(io(kind).is_transient(), "{kind:?}");
        }
        for kind in [
            std::io::ErrorKind::NotFound,
            std::io::ErrorKind::PermissionDenied,
            std::io::ErrorKind::InvalidData,
        ] {
            assert!(!io(kind).is_transient(), "{kind:?}");
        }
    }
}
