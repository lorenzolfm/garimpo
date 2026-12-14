use tracing_subscriber::Layer as _;
use tracing_subscriber::layer::SubscriberExt as _;

const SPAN_RESERVED: &[&str] = &["timestamp", "level", "target", "message"];
const EVENT_RESERVED: &[&str] = &["timestamp", "level", "target"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogFormat {
    #[default]
    Text,
    Json,
}

#[derive(Debug, PartialEq, Eq)]
pub struct LogFormatError(String);

impl std::fmt::Display for LogFormatError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for LogFormatError {}

impl std::str::FromStr for LogFormat {
    type Err = LogFormatError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "text" => Ok(Self::Text),
            "json" => Ok(Self::Json),
            _ => Err(LogFormatError("text or json".to_owned())),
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
        Err(std::env::VarError::NotUnicode(_)) => {
            Err(LogFormatError("LOG_FORMAT: not UTF-8".to_owned()))
        },
        Ok(value) if value.is_empty() => Err(LogFormatError("LOG_FORMAT: empty".to_owned())),
        Ok(value) => {
            value.parse().map_err(|error| LogFormatError(format!("LOG_FORMAT={value}: {error}")))
        },
    }
}

struct SpanFields(serde_json::Map<String, serde_json::Value>);

struct JsonVisitor<'a> {
    fields: &'a mut serde_json::Map<String, serde_json::Value>,
    skip: &'static [&'static str],
}

impl JsonVisitor<'_> {
    fn insert(&mut self, field: &tracing::field::Field, value: serde_json::Value) {
        let name = field.name();
        if self.skip.contains(&name) {
            return;
        }
        self.fields.insert(name.to_owned(), value);
    }
}

impl tracing::field::Visit for JsonVisitor<'_> {
    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        let json = serde_json::Number::from_f64(value).map_or_else(
            || serde_json::Value::String(value.to_string()),
            serde_json::Value::Number,
        );
        self.insert(field, json);
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.insert(field, serde_json::Value::from(value));
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.insert(field, serde_json::Value::from(value));
    }

    fn record_i128(&mut self, field: &tracing::field::Field, value: i128) {
        let json = i64::try_from(value)
            .map_or_else(|_| serde_json::Value::String(value.to_string()), serde_json::Value::from);
        self.insert(field, json);
    }

    fn record_u128(&mut self, field: &tracing::field::Field, value: u128) {
        let json = u64::try_from(value)
            .map_or_else(|_| serde_json::Value::String(value.to_string()), serde_json::Value::from);
        self.insert(field, json);
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.insert(field, serde_json::Value::Bool(value));
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.insert(field, serde_json::Value::String(value.to_owned()));
    }

    fn record_error(
        &mut self,
        field: &tracing::field::Field,
        value: &(dyn std::error::Error + 'static),
    ) {
        self.insert(field, serde_json::Value::String(value.to_string()));
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.insert(field, serde_json::Value::String(format!("{value:?}")));
    }
}

struct JsonLayer<W> {
    writer: W,
}

impl<S, W> tracing_subscriber::Layer<S> for JsonLayer<W>
where
    S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
    W: for<'writer> tracing_subscriber::fmt::MakeWriter<'writer> + 'static,
{
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let mut fields = serde_json::Map::new();
        let mut visitor = JsonVisitor { fields: &mut fields, skip: SPAN_RESERVED };
        attrs.record(&mut visitor);
        span.extensions_mut().insert(SpanFields(fields));
    }

    fn on_record(
        &self,
        id: &tracing::span::Id,
        values: &tracing::span::Record<'_>,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let mut extensions = span.extensions_mut();
        if let Some(fields) = extensions.get_mut::<SpanFields>() {
            let mut visitor = JsonVisitor { fields: &mut fields.0, skip: SPAN_RESERVED };
            values.record(&mut visitor);
        } else {
            let mut fields = serde_json::Map::new();
            let mut visitor = JsonVisitor { fields: &mut fields, skip: SPAN_RESERVED };
            values.record(&mut visitor);
            extensions.insert(SpanFields(fields));
        }
    }

    fn on_event(&self, event: &tracing::Event<'_>, ctx: tracing_subscriber::layer::Context<'_, S>) {
        let mut map = serde_json::Map::new();
        let mut timestamp = String::with_capacity(32);
        let mut time_writer = tracing_subscriber::fmt::format::Writer::new(&mut timestamp);
        if tracing_subscriber::fmt::time::FormatTime::format_time(
            &tracing_subscriber::fmt::time::SystemTime,
            &mut time_writer,
        )
        .is_ok()
        {
            map.insert("timestamp".to_owned(), serde_json::Value::String(timestamp));
        }
        map.insert(
            "level".to_owned(),
            serde_json::Value::String(event.metadata().level().as_str().to_owned()),
        );
        map.insert(
            "target".to_owned(),
            serde_json::Value::String(event.metadata().target().to_owned()),
        );

        if let Some(scope) = ctx.event_scope(event) {
            for span in scope.from_root() {
                let extensions = span.extensions();
                if let Some(fields) = extensions.get::<SpanFields>() {
                    for (key, value) in &fields.0 {
                        map.insert(key.clone(), value.clone());
                    }
                }
            }
        }

        let mut visitor = JsonVisitor { fields: &mut map, skip: EVENT_RESERVED };
        event.record(&mut visitor);

        let mut bytes = Vec::with_capacity(256);
        if serde_json::to_writer(&mut bytes, &serde_json::Value::Object(map)).is_ok() {
            bytes.push(b'\n');
            let mut writer = self.writer.make_writer_for(event.metadata());
            drop(std::io::Write::write_all(&mut writer, &bytes));
        }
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
    let layer = match format {
        LogFormat::Text => tracing_subscriber::fmt::layer().with_writer(writer).boxed(),
        LogFormat::Json => JsonLayer { writer }.boxed(),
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
        assert_eq!(
            crate::logging::parse_log_format_env(Ok(String::new())).unwrap_err().to_string(),
            "LOG_FORMAT: empty"
        );
        assert_eq!(
            crate::logging::parse_log_format_env(Ok("yaml".to_owned())).unwrap_err().to_string(),
            "LOG_FORMAT=yaml: text or json"
        );
        assert_eq!(
            crate::logging::parse_log_format_env(Err(std::env::VarError::NotUnicode(
                "\u{FFFD}".into()
            )))
            .unwrap_err()
            .to_string(),
            "LOG_FORMAT: not UTF-8"
        );
    }

    #[test]
    fn worker_json_logs_carry_level_target_message_and_job_span_fields() {
        let lines = Lines::default();
        let filter = tracing_subscriber::EnvFilter::new("info");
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
