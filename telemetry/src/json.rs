use opentelemetry::trace::TraceContextExt as _;

const SPAN_RESERVED: &[&str] = &["timestamp", "level", "target", "message", "trace_id"];
const EVENT_RESERVED: &[&str] = &["timestamp", "level", "target"];
const SPAN_DEPTH_MAX: usize = 128;

const _: () = assert!(SPAN_DEPTH_MAX > 0);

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

pub(crate) struct JsonEventFilter(tracing_subscriber::EnvFilter);

impl JsonEventFilter {
    pub(crate) const fn new(inner: tracing_subscriber::EnvFilter) -> Self {
        Self(inner)
    }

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

pub(crate) enum StdoutFilter {
    Text(tracing_subscriber::EnvFilter),
    Json(JsonEventFilter),
}

impl<S> tracing_subscriber::layer::Filter<S> for StdoutFilter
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

pub(crate) struct JsonLayer<W> {
    writer: W,
    dispatch: std::sync::OnceLock<tracing::dispatcher::WeakDispatch>,
}

pub(crate) fn layer<W>(writer: W) -> JsonLayer<W> {
    JsonLayer { writer, dispatch: std::sync::OnceLock::new() }
}

fn active_trace_id<S>(
    dispatch: Option<&tracing::Dispatch>,
    event: &tracing::Event<'_>,
    ctx: &tracing_subscriber::layer::Context<'_, S>,
) -> Option<opentelemetry::trace::TraceId>
where
    S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
{
    if event.is_root() {
        return None;
    }
    if let (Some(dispatch), Some(scope)) = (dispatch, ctx.event_scope(event)) {
        for span in scope.take(SPAN_DEPTH_MAX) {
            if let Some(otel_context) =
                tracing_opentelemetry::get_otel_context(&span.id(), dispatch)
            {
                let span_context = otel_context.span().span_context().clone();
                if span_context.is_valid() {
                    let trace_id = span_context.trace_id();
                    assert_ne!(trace_id, opentelemetry::trace::TraceId::INVALID);
                    return Some(trace_id);
                }
            }
        }
    }
    if event.is_contextual() {
        let ambient = opentelemetry::Context::current();
        let ambient_context = ambient.span().span_context().clone();
        if ambient_context.is_valid() {
            let trace_id = ambient_context.trace_id();
            assert_ne!(trace_id, opentelemetry::trace::TraceId::INVALID);
            return Some(trace_id);
        }
    }
    None
}

impl<S, W> tracing_subscriber::Layer<S> for JsonLayer<W>
where
    S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
    W: for<'writer> tracing_subscriber::fmt::MakeWriter<'writer> + 'static,
{
    fn on_register_dispatch(&self, subscriber: &tracing::Dispatch) {
        drop(self.dispatch.set(subscriber.downgrade()));
    }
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
        let dispatch = self.dispatch.get().and_then(tracing::dispatcher::WeakDispatch::upgrade);
        let trace_id = active_trace_id(dispatch.as_ref(), event, &ctx);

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

        if let Some(trace_id) = trace_id {
            map.insert("trace_id".to_owned(), serde_json::Value::String(trace_id.to_string()));
        }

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
