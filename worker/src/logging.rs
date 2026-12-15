use tracing_subscriber::Layer as _;
use tracing_subscriber::layer::SubscriberExt as _;

const SPAN_RESERVED: &[&str] = &["timestamp", "level", "target", "message"];
const EVENT_RESERVED: &[&str] = &["timestamp", "level", "target"];
const SPAN_DEPTH_MAX: usize = 128;

const _: () = assert!(SPAN_DEPTH_MAX > 0);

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

struct SpanFields(serde_json::Map<String, serde_json::Value>);

struct JsonVisitor<'a> {
    fields: &'a mut serde_json::Map<String, serde_json::Value>,
    skip: &'static [&'static str],
}

impl JsonVisitor<'_> {
    fn insert(&mut self, field: &tracing::field::Field, value: serde_json::Value) {
        let name = field.name();
        assert!(!name.is_empty(), "tracing field name must not be empty");
        if self.skip.contains(&name) {
            return;
        }
        assert!(!self.skip.contains(&name));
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

struct JsonEventFilter(tracing_subscriber::EnvFilter);

impl JsonEventFilter {
    fn is_off<S>(&self) -> bool
    where
        S: tracing::Subscriber,
    {
        tracing_subscriber::layer::Filter::<S>::max_level_hint(&self.0)
            == Some(tracing_subscriber::filter::LevelFilter::OFF)
    }
}

impl<S> tracing_subscriber::layer::Filter<S> for JsonEventFilter
where
    S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
{
    fn enabled(
        &self,
        meta: &tracing::Metadata<'_>,
        cx: &tracing_subscriber::layer::Context<'_, S>,
    ) -> bool {
        if meta.is_span() {
            if self.is_off::<S>() {
                return false;
            }
            if *meta.level() <= tracing::Level::INFO {
                return true;
            }
        }
        tracing_subscriber::layer::Filter::<S>::enabled(&self.0, meta, cx)
    }

    fn callsite_enabled(
        &self,
        meta: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        if meta.is_span() {
            if self.is_off::<S>() {
                return tracing::subscriber::Interest::never();
            }
            if *meta.level() <= tracing::Level::INFO {
                return tracing::subscriber::Interest::always();
            }
        }
        tracing_subscriber::layer::Filter::<S>::callsite_enabled(&self.0, meta)
    }

    fn max_level_hint(&self) -> Option<tracing_subscriber::filter::LevelFilter> {
        let inner = tracing_subscriber::layer::Filter::<S>::max_level_hint(&self.0)?;
        if inner == tracing_subscriber::filter::LevelFilter::OFF {
            return Some(tracing_subscriber::filter::LevelFilter::OFF);
        }
        Some(inner.max(tracing_subscriber::filter::LevelFilter::INFO))
    }

    fn event_enabled(
        &self,
        event: &tracing::Event<'_>,
        cx: &tracing_subscriber::layer::Context<'_, S>,
    ) -> bool {
        tracing_subscriber::layer::Filter::<S>::event_enabled(&self.0, event, cx)
    }

    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        tracing_subscriber::layer::Filter::<S>::on_new_span(&self.0, attrs, id, ctx);
    }

    fn on_record(
        &self,
        id: &tracing::span::Id,
        values: &tracing::span::Record<'_>,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        tracing_subscriber::layer::Filter::<S>::on_record(&self.0, id, values, ctx);
    }

    fn on_enter(&self, id: &tracing::span::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
        tracing_subscriber::layer::Filter::<S>::on_enter(&self.0, id, ctx);
    }

    fn on_exit(&self, id: &tracing::span::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
        tracing_subscriber::layer::Filter::<S>::on_exit(&self.0, id, ctx);
    }

    fn on_close(&self, id: tracing::span::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
        tracing_subscriber::layer::Filter::<S>::on_close(&self.0, id, ctx);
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
            assert!(!timestamp.is_empty(), "formatted timestamp must not be empty");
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
            for span in scope.from_root().take(SPAN_DEPTH_MAX) {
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
        if let Err(error) = serde_json::to_writer(&mut bytes, &serde_json::Value::Object(map)) {
            unreachable!("serializing serde_json::Value::Object into Vec<u8> cannot fail: {error}");
        }
        bytes.push(b'\n');
        assert!(bytes.len() > 1);
        assert_eq!(bytes.last(), Some(&b'\n'));
        let mut writer = self.writer.make_writer_for(event.metadata());
        drop(std::io::Write::write_all(&mut writer, &bytes));
    }
}

enum WorkerFilter {
    Text(tracing_subscriber::EnvFilter),
    Json(JsonEventFilter),
}

impl<S> tracing_subscriber::layer::Filter<S> for WorkerFilter
where
    S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
{
    fn enabled(
        &self,
        meta: &tracing::Metadata<'_>,
        cx: &tracing_subscriber::layer::Context<'_, S>,
    ) -> bool {
        match self {
            Self::Text(filter) => tracing_subscriber::layer::Filter::<S>::enabled(filter, meta, cx),
            Self::Json(filter) => filter.enabled(meta, cx),
        }
    }

    fn callsite_enabled(
        &self,
        meta: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        match self {
            Self::Text(filter) => {
                tracing_subscriber::layer::Filter::<S>::callsite_enabled(filter, meta)
            },
            Self::Json(filter) => {
                tracing_subscriber::layer::Filter::<S>::callsite_enabled(filter, meta)
            },
        }
    }

    fn max_level_hint(&self) -> Option<tracing_subscriber::filter::LevelFilter> {
        match self {
            Self::Text(filter) => tracing_subscriber::layer::Filter::<S>::max_level_hint(filter),
            Self::Json(filter) => tracing_subscriber::layer::Filter::<S>::max_level_hint(filter),
        }
    }

    fn event_enabled(
        &self,
        event: &tracing::Event<'_>,
        cx: &tracing_subscriber::layer::Context<'_, S>,
    ) -> bool {
        match self {
            Self::Text(filter) => {
                tracing_subscriber::layer::Filter::<S>::event_enabled(filter, event, cx)
            },
            Self::Json(filter) => filter.event_enabled(event, cx),
        }
    }

    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        match self {
            Self::Text(filter) => {
                tracing_subscriber::layer::Filter::<S>::on_new_span(filter, attrs, id, ctx);
            },
            Self::Json(filter) => filter.on_new_span(attrs, id, ctx),
        }
    }

    fn on_record(
        &self,
        id: &tracing::span::Id,
        values: &tracing::span::Record<'_>,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        match self {
            Self::Text(filter) => {
                tracing_subscriber::layer::Filter::<S>::on_record(filter, id, values, ctx);
            },
            Self::Json(filter) => filter.on_record(id, values, ctx),
        }
    }

    fn on_enter(&self, id: &tracing::span::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
        match self {
            Self::Text(filter) => {
                tracing_subscriber::layer::Filter::<S>::on_enter(filter, id, ctx);
            },
            Self::Json(filter) => filter.on_enter(id, ctx),
        }
    }

    fn on_exit(&self, id: &tracing::span::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
        match self {
            Self::Text(filter) => {
                tracing_subscriber::layer::Filter::<S>::on_exit(filter, id, ctx);
            },
            Self::Json(filter) => filter.on_exit(id, ctx),
        }
    }

    fn on_close(&self, id: tracing::span::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
        match self {
            Self::Text(filter) => {
                tracing_subscriber::layer::Filter::<S>::on_close(filter, id, ctx);
            },
            Self::Json(filter) => filter.on_close(id, ctx),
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
    let (layer, filter) = match format {
        LogFormat::Text => (
            tracing_subscriber::fmt::layer().with_writer(writer).boxed(),
            WorkerFilter::Text(filter),
        ),
        LogFormat::Json => {
            (JsonLayer { writer }.boxed(), WorkerFilter::Json(JsonEventFilter(filter)))
        },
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
