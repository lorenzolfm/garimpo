use opentelemetry::trace::TraceContextExt as _;
use tracing_opentelemetry::OpenTelemetrySpanExt as _;

const SPAN_RESERVED: &[&str] = &["timestamp", "level", "target", "message"];
const EVENT_RESERVED: &[&str] = &["timestamp", "level", "target"];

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

pub(crate) struct JsonLayer<W> {
    writer: W,
}

pub(crate) const fn layer<W>(writer: W) -> JsonLayer<W> {
    JsonLayer { writer }
}

fn active_trace_id(event: &tracing::Event<'_>) -> Option<opentelemetry::trace::TraceId> {
    if event.is_root() {
        return None;
    }
    if event.is_contextual() {
        let current = tracing::Span::current().context();
        let span_context = current.span().span_context().clone();
        if span_context.is_valid() {
            return Some(span_context.trace_id());
        }
        let ambient = opentelemetry::Context::current();
        let ambient_context = ambient.span().span_context().clone();
        if ambient_context.is_valid() {
            return Some(ambient_context.trace_id());
        }
    }
    None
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
        let trace_id = active_trace_id(event);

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

        if let Some(trace_id) = trace_id {
            map.entry("trace_id".to_owned())
                .or_insert_with(|| serde_json::Value::String(trace_id.to_string()));
        }

        let mut bytes = Vec::with_capacity(256);
        if serde_json::to_writer(&mut bytes, &serde_json::Value::Object(map)).is_ok() {
            bytes.push(b'\n');
            let mut writer = self.writer.make_writer_for(event.metadata());
            drop(std::io::Write::write_all(&mut writer, &bytes));
        }
    }
}
