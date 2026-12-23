use tracing_subscriber::Layer as _;
use tracing_subscriber::layer::SubscriberExt as _;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogFormat {
    #[default]
    Text,
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseLogFormatError;

impl std::fmt::Display for ParseLogFormatError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("text or json")
    }
}

impl std::error::Error for ParseLogFormatError {}

#[derive(Debug, PartialEq, Eq)]
pub enum LogFormatError {
    NotUtf8,
    Empty,
    Invalid(String),
}

impl std::fmt::Display for LogFormatError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotUtf8 => formatter.write_str("LOG_FORMAT: not UTF-8"),
            Self::Empty => formatter.write_str("LOG_FORMAT: empty"),
            Self::Invalid(value) => write!(formatter, "LOG_FORMAT={value}: text or json"),
        }
    }
}

impl std::error::Error for LogFormatError {}

impl std::str::FromStr for LogFormat {
    type Err = ParseLogFormatError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "text" => Ok(Self::Text),
            "json" => Ok(Self::Json),
            _ => Err(ParseLogFormatError),
        }
    }
}

pub fn log_format_from_env() -> Result<LogFormat, LogFormatError> {
    #[expect(
        clippy::disallowed_methods,
        reason = "garimpo-worker reads LOG_FORMAT once at startup"
    )]
    let raw = std::env::var("LOG_FORMAT");
    parse_log_format_env(raw)
}

fn parse_log_format_env(
    raw: Result<String, std::env::VarError>,
) -> Result<LogFormat, LogFormatError> {
    match raw {
        Err(std::env::VarError::NotPresent) => Ok(LogFormat::Text),
        Err(std::env::VarError::NotUnicode(_)) => Err(LogFormatError::NotUtf8),
        Ok(value) if value.is_empty() => Err(LogFormatError::Empty),
        Ok(value) => value.parse().map_err(|_| LogFormatError::Invalid(value)),
    }
}

pub fn subscriber<W>(
    format: LogFormat,
    filter: tracing_subscriber::EnvFilter,
    writer: W,
) -> impl tracing::Subscriber + Send + Sync + 'static
where
    W: for<'writer> tracing_subscriber::fmt::MakeWriter<'writer> + Send + Sync + 'static,
{
    let (layer, filter) = match format {
        LogFormat::Text => (
            tracing_subscriber::fmt::layer().with_writer(writer).boxed(),
            json_logging::FormatFilter::Text(filter),
        ),
        LogFormat::Json => (
            json_logging::JsonLayer::new(writer).boxed(),
            json_logging::FormatFilter::Json(json_logging::JsonEventFilter::new(filter)),
        ),
    };
    tracing_subscriber::registry().with(layer.with_filter(filter))
}

#[cfg(test)]
mod tests {
    #[derive(Clone, Default)]
    struct Lines(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Lines {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl tracing_subscriber::fmt::MakeWriter<'_> for Lines {
        type Writer = Self;

        fn make_writer(&self) -> Self {
            self.clone()
        }
    }

    #[test]
    fn log_format_env_defaults_to_text_and_validates_values() {
        assert_eq!(
            crate::logging::parse_log_format_env(Err(std::env::VarError::NotPresent)),
            Ok(crate::logging::LogFormat::Text)
        );
        assert_eq!(
            crate::logging::parse_log_format_env(Ok("text".to_owned())),
            Ok(crate::logging::LogFormat::Text)
        );
        assert_eq!(
            crate::logging::parse_log_format_env(Ok("json".to_owned())),
            Ok(crate::logging::LogFormat::Json)
        );
        let empty = crate::logging::parse_log_format_env(Ok(String::new())).unwrap_err();
        assert_eq!(empty, crate::logging::LogFormatError::Empty);
        assert_eq!(empty.to_string(), "LOG_FORMAT: empty");

        let invalid = crate::logging::parse_log_format_env(Ok("yaml".to_owned())).unwrap_err();
        assert_eq!(invalid, crate::logging::LogFormatError::Invalid("yaml".to_owned()));
        assert_eq!(invalid.to_string(), "LOG_FORMAT=yaml: text or json");

        let not_utf8 = crate::logging::parse_log_format_env(Err(std::env::VarError::NotUnicode(
            "\u{FFFD}".into(),
        )))
        .unwrap_err();
        assert_eq!(not_utf8, crate::logging::LogFormatError::NotUtf8);
        assert_eq!(not_utf8.to_string(), "LOG_FORMAT: not UTF-8");
    }

    #[test]
    fn worker_json_logs_carry_level_target_message_and_job_span_fields() {
        let lines = Lines::default();
        let filter = tracing_subscriber::EnvFilter::new("warn");
        let subscriber =
            crate::logging::subscriber(crate::logging::LogFormat::Json, filter, lines.clone());

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!(
                "job",
                job_id = 77_i64,
                lease_id = 3_i64,
                run_id = 12_i64,
                project = "garimpo",
            );
            span.in_scope(|| {
                tracing::info!(target: "garimpo_worker::job", "filtered info");
                tracing::error!(target: "garimpo_worker::job", "lease renewal failed");
            });
        });

        let text = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
        let raw_lines: Vec<_> = text.lines().collect();
        assert_eq!(raw_lines.len(), 1, "{text}");
        let parsed: serde_json::Value = serde_json::from_str(raw_lines[0]).unwrap();
        assert_eq!(parsed["level"], "ERROR");
        assert_eq!(parsed["target"], "garimpo_worker::job");
        assert_eq!(parsed["message"], "lease renewal failed");
        assert_eq!(parsed["run_id"], 12);
        assert_eq!(parsed["job_id"], 77);
        assert_eq!(parsed["project"], "garimpo");
        assert!(parsed["timestamp"].as_str().is_some_and(|ts| ts.ends_with('Z')), "{parsed}");
    }
}
