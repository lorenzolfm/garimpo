use opentelemetry::trace::TraceContextExt as _;

pub(crate) struct OtelEnricher {
    dispatch: std::sync::OnceLock<tracing::dispatcher::WeakDispatch>,
}

impl OtelEnricher {
    const fn new() -> Self {
        Self { dispatch: std::sync::OnceLock::new() }
    }
}

impl json_logging::EventEnricher for OtelEnricher {
    const SPAN_RESERVED: &'static [&'static str] =
        &["timestamp", "level", "target", "message", "trace_id"];

    fn on_register_dispatch(&self, subscriber: &tracing::Dispatch) {
        drop(self.dispatch.set(subscriber.downgrade()));
    }

    fn enrich<S>(
        &self,
        event: &tracing::Event<'_>,
        ctx: &tracing_subscriber::layer::Context<'_, S>,
        fields: &mut serde_json::Map<String, serde_json::Value>,
    ) where
        S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
    {
        let dispatch = self.dispatch.get().and_then(tracing::dispatcher::WeakDispatch::upgrade);
        if let Some(trace_id) = active_trace_id(dispatch.as_ref(), event, ctx) {
            fields.insert("trace_id".to_owned(), serde_json::Value::String(trace_id.to_string()));
        }
    }
}

pub(crate) fn layer<W>(writer: W) -> json_logging::JsonLayer<W, OtelEnricher> {
    json_logging::JsonLayer::with_enricher(writer, OtelEnricher::new())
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
        for span in scope.take(json_logging::SPAN_DEPTH_MAX) {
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
