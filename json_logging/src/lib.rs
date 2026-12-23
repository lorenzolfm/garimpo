pub const SPAN_DEPTH_MAX: usize = 128;

const EVENT_RESERVED: &[&str] = &["timestamp", "level", "target"];
const SPAN_RESERVED: &[&str] = &["timestamp", "level", "target", "message"];

const _: () = assert!(SPAN_DEPTH_MAX > 0);

struct SpanFields(serde_json::Map<String, serde_json::Value>);

struct JsonVisitor<'a> {
    fields: &'a mut serde_json::Map<String, serde_json::Value>,
    skip: &'static [&'static [&'static str]],
}

impl JsonVisitor<'_> {
    fn insert(&mut self, field: &tracing::field::Field, value: serde_json::Value) {
        let name = field.name();
        assert!(!name.is_empty(), "tracing field name must not be empty");
        if self.skip.iter().any(|reserved| reserved.contains(&name)) {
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

pub struct JsonEventFilter(tracing_subscriber::EnvFilter);

impl JsonEventFilter {
    #[must_use]
    pub const fn new(inner: tracing_subscriber::EnvFilter) -> Self {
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

pub enum FormatFilter {
    Text(tracing_subscriber::EnvFilter),
    Json(JsonEventFilter),
}

impl<S> tracing_subscriber::layer::Filter<S> for FormatFilter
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

pub trait EventEnricher {
    const SPAN_RESERVED_EXTRA: &'static [&'static str] = &[];

    fn on_register_dispatch(&self, _subscriber: &tracing::Dispatch) {}

    fn enrich<S>(
        &self,
        _event: &tracing::Event<'_>,
        _ctx: &tracing_subscriber::layer::Context<'_, S>,
        _fields: &mut serde_json::Map<String, serde_json::Value>,
    ) where
        S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
    {
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopEnricher;

impl EventEnricher for NoopEnricher {}

pub struct JsonLayer<W, E = NoopEnricher> {
    writer: W,
    enricher: E,
}

impl<W> JsonLayer<W, NoopEnricher> {
    #[must_use]
    pub const fn new(writer: W) -> Self {
        Self { writer, enricher: NoopEnricher }
    }
}

impl<W, E> JsonLayer<W, E> {
    #[must_use]
    pub const fn with_enricher(writer: W, enricher: E) -> Self {
        Self { writer, enricher }
    }
}

impl<W, E> JsonLayer<W, E>
where
    E: EventEnricher,
{
    const SPAN_SKIP: &'static [&'static [&'static str]] = &[SPAN_RESERVED, E::SPAN_RESERVED_EXTRA];
}

impl<S, W, E> tracing_subscriber::Layer<S> for JsonLayer<W, E>
where
    S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
    W: for<'writer> tracing_subscriber::fmt::MakeWriter<'writer> + 'static,
    E: EventEnricher + 'static,
{
    fn on_register_dispatch(&self, subscriber: &tracing::Dispatch) {
        self.enricher.on_register_dispatch(subscriber);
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
        let mut visitor = JsonVisitor { fields: &mut fields, skip: Self::SPAN_SKIP };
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
            let mut visitor = JsonVisitor { fields: &mut fields.0, skip: Self::SPAN_SKIP };
            values.record(&mut visitor);
        } else {
            let mut fields = serde_json::Map::new();
            let mut visitor = JsonVisitor { fields: &mut fields, skip: Self::SPAN_SKIP };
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

        let mut visitor = JsonVisitor { fields: &mut map, skip: &[EVENT_RESERVED] };
        event.record(&mut visitor);

        self.enricher.enrich(event, &ctx, &mut map);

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

#[cfg(test)]
mod tests {
    use tracing_subscriber::Layer as _;
    use tracing_subscriber::layer::SubscriberExt as _;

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

    struct CustomEnricher {
        registered: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    impl crate::EventEnricher for CustomEnricher {
        const SPAN_RESERVED_EXTRA: &'static [&'static str] = &["custom_id", "custom_absent"];

        fn on_register_dispatch(&self, _subscriber: &tracing::Dispatch) {
            self.registered.store(true, std::sync::atomic::Ordering::SeqCst);
        }

        fn enrich<S>(
            &self,
            _event: &tracing::Event<'_>,
            _ctx: &tracing_subscriber::layer::Context<'_, S>,
            fields: &mut serde_json::Map<String, serde_json::Value>,
        ) where
            S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
        {
            fields.insert("custom_id".to_owned(), serde_json::Value::String("enriched".to_owned()));
        }
    }

    #[test]
    fn json_layer_serializes_fields_flattens_spans_and_skips_reserved_keys() {
        let lines = Lines::default();
        let filter = crate::FormatFilter::Json(crate::JsonEventFilter::new(
            tracing_subscriber::EnvFilter::new("info"),
        ));
        let subscriber = tracing_subscriber::registry()
            .with(crate::JsonLayer::new(lines.clone()).with_filter(filter));

        tracing::subscriber::with_default(subscriber, || {
            let outer = tracing::info_span!(
                "outer",
                run_id = 42_i64,
                "timestamp" = "spoofed",
                "message" = "spoofed_span",
                recorded = tracing::field::Empty,
            );
            outer.in_scope(|| {
                outer.record("recorded", "added");
                let inner = tracing::info_span!("inner", job_id = 99_u64);
                inner.in_scope(|| {
                    let err = std::io::Error::other("disk full");
                    let err_ref: &dyn std::error::Error = &err;
                    tracing::info!(
                        target: "json_logging::test",
                        flag = true,
                        ratio = 1.5_f64,
                        nan = f64::NAN,
                        big_i128 = i128::MAX,
                        big_u128 = u128::MAX,
                        small_i128 = 7_i128,
                        small_u128 = 8_u128,
                        err = err_ref,
                        "level" = "spoofed_event",
                        "done"
                    );
                });
            });
        });

        let text = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
        assert!(text.ends_with('\n'));
        let raw_lines: Vec<_> = text.lines().collect();
        assert_eq!(raw_lines.len(), 1, "{text}");
        let parsed: serde_json::Value = serde_json::from_str(raw_lines[0]).unwrap();
        assert_eq!(parsed["level"], "INFO");
        assert_eq!(parsed["target"], "json_logging::test");
        assert_eq!(parsed["message"], "done");
        assert_eq!(parsed["run_id"], 42);
        assert_eq!(parsed["recorded"], "added");
        assert_eq!(parsed["job_id"], 99);
        assert_eq!(parsed["flag"], true);
        assert_eq!(parsed["ratio"], 1.5);
        assert_eq!(parsed["nan"], "NaN");
        assert_eq!(parsed["big_i128"], i128::MAX.to_string());
        assert_eq!(parsed["big_u128"], u128::MAX.to_string());
        assert_eq!(parsed["small_i128"], 7);
        assert_eq!(parsed["small_u128"], 8);
        assert_eq!(parsed["err"], "disk full");
        assert!(parsed["timestamp"].as_str().is_some_and(|ts| ts.ends_with('Z')), "{parsed}");
    }

    #[test]
    fn custom_enricher_registers_dispatch_reserves_span_keys_and_enriches_events() {
        let lines = Lines::default();
        let registered = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let enricher = CustomEnricher { registered: std::sync::Arc::clone(&registered) };
        let subscriber = tracing_subscriber::registry()
            .with(crate::JsonLayer::with_enricher(lines.clone(), enricher));

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!(
                "req",
                custom_id = "spoofed",
                custom_absent = "spoofed",
                "timestamp" = "spoofed",
                "level" = "spoofed",
                "target" = "spoofed",
                "message" = "spoofed",
                run_id = 5_i64,
            );
            span.in_scope(|| {
                tracing::info!(target: "json_logging::test", attempt = 1_i64);
            });
        });

        assert!(registered.load(std::sync::atomic::Ordering::SeqCst));
        let text = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
        let raw_lines: Vec<_> = text.lines().collect();
        assert_eq!(raw_lines.len(), 1, "{text}");
        let parsed: serde_json::Value = serde_json::from_str(raw_lines[0]).unwrap();
        assert_eq!(parsed["run_id"], 5);
        assert_eq!(parsed["custom_id"], "enriched");
        assert_eq!(parsed["attempt"], 1);
        assert_eq!(parsed["level"], "INFO");
        assert_eq!(parsed["target"], "json_logging::test");
        assert!(parsed["timestamp"].as_str().is_some_and(|ts| ts.ends_with('Z')), "{parsed}");
        assert!(parsed.get("custom_absent").is_none(), "{parsed}");
        assert!(parsed.get("message").is_none(), "{parsed}");
    }

    #[test]
    fn json_event_filter_retains_info_spans_at_warn_and_disables_all_when_off() {
        let lines = Lines::default();
        let filter = crate::FormatFilter::Json(crate::JsonEventFilter::new(
            tracing_subscriber::EnvFilter::new("warn"),
        ));
        let subscriber = tracing_subscriber::registry()
            .with(crate::JsonLayer::new(lines.clone()).with_filter(filter));

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("work", run_id = 12_i64);
            span.in_scope(|| {
                tracing::info!(target: "json_logging::test", "dropped");
                tracing::warn!(target: "json_logging::test", "kept");
            });
        });

        let text = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
        let raw_lines: Vec<_> = text.lines().collect();
        assert_eq!(raw_lines.len(), 1, "{text}");
        let parsed: serde_json::Value = serde_json::from_str(raw_lines[0]).unwrap();
        assert_eq!(parsed["level"], "WARN");
        assert_eq!(parsed["message"], "kept");
        assert_eq!(parsed["run_id"], 12);

        let off_lines = Lines::default();
        let off_filter = crate::FormatFilter::Json(crate::JsonEventFilter::new(
            tracing_subscriber::EnvFilter::new("off"),
        ));
        let off_subscriber = tracing_subscriber::registry()
            .with(crate::JsonLayer::new(off_lines.clone()).with_filter(off_filter));

        tracing::subscriber::with_default(off_subscriber, || {
            let span = tracing::info_span!("work", run_id = 12_i64);
            span.in_scope(|| {
                tracing::error!(target: "json_logging::test", "dropped");
            });
        });
        assert!(off_lines.0.lock().unwrap().is_empty());
    }
}
