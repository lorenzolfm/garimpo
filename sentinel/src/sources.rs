pub const BODY_BYTES_MAX: usize = 16 * 1024 * 1024;
pub const SERIES_MAX: usize = 10_000;
pub const LABELS_PER_SERIES_MAX: usize = 128;
pub const LABEL_VALUE_MAX_BYTES: usize = 4_096;
pub const LINES_MAX: usize = 5_000;
pub const LINE_MAX_BYTES: usize = 64 * 1024;
pub const ALERTS_MAX: usize = 5_000;
pub const TRACES_MAX: usize = 500;
pub const ANNOTATION_MAX_CHARS: usize = 4_096;
pub const DATASOURCES_MAX: usize = 1_000;
pub const LABEL_VALUES_MAX: usize = 10_000;

const _: () = assert!(SERIES_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    TooLarge { bytes: usize, max: usize },
    Json { message: String },
    Failed { error_type: String, error: String },
    UnexpectedResult { result_type: String },
    TooMany { what: &'static str, count: usize, max: usize },
    InvalidValue { value: String },
    InvalidTime { value: String },
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { bytes, max } => {
                write!(formatter, "response is {bytes} bytes, more than {max}")
            },
            Self::Json { message } => {
                write!(formatter, "response is not the expected JSON: {message}")
            },
            Self::Failed { error_type, error } => {
                write!(formatter, "the query failed ({error_type}): {error}")
            },
            Self::UnexpectedResult { result_type } => {
                write!(formatter, "expected a vector or streams result, got {result_type:?}")
            },
            Self::TooMany { what, count, max } => {
                write!(formatter, "response holds {count} {what}, more than {max}")
            },
            Self::InvalidValue { value } => write!(formatter, "{value:?} is not a sample value"),
            Self::InvalidTime { value } => write!(formatter, "{value:?} is not a valid time"),
        }
    }
}

impl std::error::Error for SourceError {}

#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub(crate) labels: std::collections::BTreeMap<String, String>,
    pub(crate) value: f64,
}

impl Sample {
    #[must_use]
    pub fn new(labels: std::collections::BTreeMap<String, String>, value: f64) -> Self {
        Self { labels, value }
    }

    #[must_use]
    pub const fn labels(&self) -> &std::collections::BTreeMap<String, String> {
        &self.labels
    }

    #[must_use]
    pub fn label(&self, name: &str) -> Option<&str> {
        self.labels.get(name).map(String::as_str)
    }

    #[must_use]
    pub const fn value(&self) -> f64 {
        self.value
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub(crate) timestamp_ns: String,
    pub(crate) line: String,
}

impl LogLine {
    #[must_use]
    pub fn line(&self) -> &str {
        &self.line
    }

    #[must_use]
    pub fn timestamp_ns(&self) -> &str {
        &self.timestamp_ns
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertState {
    Active,
    Suppressed,
    Unprocessed,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub(crate) instance: crate::fingerprint::Fingerprint,
    pub(crate) labels: std::collections::BTreeMap<String, String>,
    pub(crate) annotations: std::collections::BTreeMap<String, String>,
    pub(crate) starts_at: time::OffsetDateTime,
    pub(crate) generator_url: Option<String>,
    pub(crate) state: AlertState,
}

impl Alert {
    #[must_use]
    pub const fn labels(&self) -> &std::collections::BTreeMap<String, String> {
        &self.labels
    }

    #[must_use]
    pub const fn annotations(&self) -> &std::collections::BTreeMap<String, String> {
        &self.annotations
    }

    #[must_use]
    pub const fn starts_at(&self) -> time::OffsetDateTime {
        self.starts_at
    }

    #[must_use]
    pub fn generator_url(&self) -> Option<&str> {
        self.generator_url.as_deref()
    }

    #[must_use]
    pub const fn state(&self) -> AlertState {
        self.state
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceSummary {
    pub(crate) trace_id: String,
    pub(crate) root_service_name: Option<String>,
    pub(crate) root_trace_name: Option<String>,
    pub(crate) duration_ms: Option<u64>,
}

impl TraceSummary {
    #[must_use]
    pub fn new(
        trace_id: String,
        root_service_name: Option<String>,
        root_trace_name: Option<String>,
        duration_ms: Option<u64>,
    ) -> Self {
        Self { trace_id, root_service_name, root_trace_name, duration_ms }
    }

    #[must_use]
    pub fn trace_id(&self) -> &str {
        &self.trace_id
    }

    #[must_use]
    pub fn root_service_name(&self) -> Option<&str> {
        self.root_service_name.as_deref()
    }

    #[must_use]
    pub fn root_trace_name(&self) -> Option<&str> {
        self.root_trace_name.as_deref()
    }

    #[must_use]
    pub const fn duration_ms(&self) -> Option<u64> {
        self.duration_ms
    }
}

#[derive(serde::Deserialize)]
struct TempoSearchResponse {
    #[serde(default)]
    traces: Vec<RawTempoTrace>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTempoTrace {
    #[serde(rename = "traceID")]
    trace_id: String,
    #[serde(default)]
    root_service_name: Option<String>,
    #[serde(default)]
    root_trace_name: Option<String>,
    #[serde(default)]
    duration_ms: Option<u64>,
}

pub fn parse_tempo_search(body: &[u8]) -> Result<Vec<TraceSummary>, SourceError> {
    bounded(body)?;
    let raw: TempoSearchResponse = json(body)?;
    if raw.traces.len() > TRACES_MAX {
        return Err(SourceError::TooMany {
            what: "traces",
            count: raw.traces.len(),
            max: TRACES_MAX,
        });
    }
    let traces: Vec<TraceSummary> = raw
        .traces
        .into_iter()
        .filter(|entry| !entry.trace_id.trim().is_empty())
        .map(|entry| TraceSummary {
            trace_id: crate::finding::one_line(&entry.trace_id, 128),
            root_service_name: entry
                .root_service_name
                .map(|value| crate::finding::one_line(&value, crate::finding::SUBJECT_MAX_CHARS))
                .filter(|value| !value.is_empty()),
            root_trace_name: entry
                .root_trace_name
                .map(|value| crate::finding::one_line(&value, crate::finding::TITLE_MAX_CHARS))
                .filter(|value| !value.is_empty()),
            duration_ms: entry.duration_ms,
        })
        .collect();
    assert!(traces.len() <= TRACES_MAX);
    Ok(traces)
}

#[derive(serde::Deserialize)]
struct Envelope {
    status: String,
    #[serde(default)]
    data: Option<serde_json::Value>,
    #[serde(default, rename = "errorType")]
    error_type: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(serde::Deserialize)]
struct Data {
    #[serde(rename = "resultType")]
    result_type: String,
    result: serde_json::Value,
}

#[derive(serde::Deserialize)]
struct VectorItem {
    #[serde(default)]
    metric: std::collections::BTreeMap<String, String>,
    value: (serde_json::Value, String),
}

#[derive(serde::Deserialize)]
struct StreamItem {
    #[serde(default)]
    values: Vec<(String, String)>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAlert {
    #[serde(flatten)]
    fields: AlertFields,
    #[serde(default)]
    status: Option<RawAlertStatus>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AlertFields {
    #[serde(default)]
    labels: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    annotations: std::collections::BTreeMap<String, String>,
    starts_at: String,
    #[serde(default, rename = "generatorURL")]
    generator_url: Option<String>,
}

#[derive(serde::Deserialize)]
struct RawAlertStatus {
    #[serde(default)]
    state: Option<String>,
}

fn bounded(body: &[u8]) -> Result<(), SourceError> {
    if body.len() > BODY_BYTES_MAX {
        return Err(SourceError::TooLarge { bytes: body.len(), max: BODY_BYTES_MAX });
    }
    Ok(())
}

fn json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, SourceError> {
    serde_json::from_slice(body).map_err(|error| SourceError::Json { message: error.to_string() })
}

fn json_value<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<T, SourceError> {
    serde_json::from_value(value).map_err(|error| SourceError::Json { message: error.to_string() })
}

fn data(body: &[u8]) -> Result<Data, SourceError> {
    bounded(body)?;
    let envelope: Envelope = json(body)?;
    if envelope.status != "success" {
        return Err(SourceError::Failed {
            error_type: envelope.error_type.unwrap_or_else(|| envelope.status.clone()),
            error: envelope.error.unwrap_or_default(),
        });
    }
    let Some(value) = envelope.data else {
        return Err(SourceError::Json { message: "a successful response holds data".to_owned() });
    };
    json_value(value)
}

fn check_labels(labels: &std::collections::BTreeMap<String, String>) -> Result<(), SourceError> {
    if labels.len() > LABELS_PER_SERIES_MAX {
        return Err(SourceError::TooMany {
            what: "labels on one series",
            count: labels.len(),
            max: LABELS_PER_SERIES_MAX,
        });
    }
    if let Some(value) = labels.values().find(|value| value.len() > LABEL_VALUE_MAX_BYTES) {
        return Err(SourceError::TooMany {
            what: "bytes in one label value",
            count: value.len(),
            max: LABEL_VALUE_MAX_BYTES,
        });
    }
    Ok(())
}

pub fn parse_value(text: &str) -> Result<f64, SourceError> {
    text.parse::<f64>().map_err(|_| SourceError::InvalidValue { value: text.to_owned() })
}

pub fn parse_vector(body: &[u8]) -> Result<Vec<Sample>, SourceError> {
    let data = data(body)?;
    match data.result_type.as_str() {
        "vector" => {
            let items: Vec<VectorItem> = json_value(data.result)?;
            if items.len() > SERIES_MAX {
                return Err(SourceError::TooMany {
                    what: "series",
                    count: items.len(),
                    max: SERIES_MAX,
                });
            }
            let mut samples = Vec::with_capacity(items.len());
            for item in items {
                check_labels(&item.metric)?;
                let value = parse_value(&item.value.1)?;
                samples.push(Sample { labels: item.metric, value });
            }
            assert!(samples.len() <= SERIES_MAX);
            Ok(samples)
        },
        "scalar" => {
            let (_, value): (serde_json::Value, String) = json_value(data.result)?;
            Ok(vec![Sample {
                labels: std::collections::BTreeMap::new(),
                value: parse_value(&value)?,
            }])
        },
        other => Err(SourceError::UnexpectedResult { result_type: other.to_owned() }),
    }
}

pub fn parse_streams(body: &[u8]) -> Result<Vec<LogLine>, SourceError> {
    let data = data(body)?;
    if data.result_type != "streams" {
        return Err(SourceError::UnexpectedResult { result_type: data.result_type });
    }
    let items: Vec<StreamItem> = json_value(data.result)?;
    let total: usize = items.iter().map(|item| item.values.len()).sum();
    if total > LINES_MAX {
        return Err(SourceError::TooMany { what: "log lines", count: total, max: LINES_MAX });
    }
    let mut lines: Vec<LogLine> = Vec::with_capacity(total);
    for item in items {
        for (timestamp_ns, mut line) in item.values {
            let mut end = line.len().min(LINE_MAX_BYTES);
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            line.truncate(end);
            lines.push(LogLine { timestamp_ns, line });
        }
    }
    lines.sort_by(|left, right| {
        right
            .timestamp_ns
            .len()
            .cmp(&left.timestamp_ns.len())
            .then_with(|| right.timestamp_ns.cmp(&left.timestamp_ns))
    });
    assert!(lines.len() <= LINES_MAX);
    Ok(lines)
}

pub fn parse_alerts(body: &[u8]) -> Result<Vec<Alert>, SourceError> {
    bounded(body)?;
    let raw: Vec<RawAlert> = json(body)?;
    if raw.len() > ALERTS_MAX {
        return Err(SourceError::TooMany { what: "alerts", count: raw.len(), max: ALERTS_MAX });
    }
    let mut alerts = Vec::with_capacity(raw.len());
    for alert in raw {
        let state = match alert.status.and_then(|status| status.state).as_deref() {
            Some("active") => AlertState::Active,
            Some("suppressed") => AlertState::Suppressed,
            Some("unprocessed") => AlertState::Unprocessed,
            _ => AlertState::Unknown,
        };
        alerts.push(alert.fields.into_alert(state)?);
    }
    assert!(alerts.len() <= ALERTS_MAX);
    Ok(alerts)
}

impl AlertFields {
    pub(crate) fn into_alert(self, state: AlertState) -> Result<Alert, SourceError> {
        check_labels(&self.labels)?;
        let starts_at = time::OffsetDateTime::parse(
            &self.starts_at,
            &time::format_description::well_known::Rfc3339,
        )
        .map_err(|_| SourceError::InvalidTime { value: self.starts_at.clone() })?;
        let annotations = self
            .annotations
            .into_iter()
            .map(|(key, value)| (key, crate::finding::bounded_text(&value, ANNOTATION_MAX_CHARS)))
            .collect();
        Ok(Alert {
            instance: crate::fingerprint::Fingerprint::of_alert_labels(&self.labels),
            labels: self.labels,
            annotations,
            starts_at,
            generator_url: self.generator_url.filter(|url| {
                (url.starts_with("https://") || url.starts_with("http://"))
                    && !url.chars().any(char::is_control)
            }),
            state,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Datasource {
    pub uid: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type")]
    pub plugin: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenReach {
    ReadsOnly,
    Changes,
}

const READING_VERBS: [&str; 6] = ["read", "list", "query", "get", "access", "explore"];

#[derive(serde::Deserialize)]
struct GrafanaHealth {
    database: String,
}

pub fn parse_grafana_health(body: &[u8]) -> Result<String, SourceError> {
    bounded(body)?;
    let health: GrafanaHealth = json(body)?;
    Ok(health.database)
}

pub fn parse_datasources(body: &[u8]) -> Result<Vec<Datasource>, SourceError> {
    bounded(body)?;
    let listed: Vec<Datasource> = json(body)?;
    if listed.len() > DATASOURCES_MAX {
        return Err(SourceError::TooMany {
            what: "datasources",
            count: listed.len(),
            max: DATASOURCES_MAX,
        });
    }
    Ok(listed)
}

pub fn parse_token_reach(body: &[u8]) -> Result<TokenReach, SourceError> {
    bounded(body)?;
    let granted: std::collections::BTreeMap<String, Vec<String>> = json(body)?;
    let reads = |action: &String| {
        action.rsplit([':', '.']).next().is_some_and(|verb| READING_VERBS.contains(&verb))
    };
    Ok(if granted.keys().all(reads) { TokenReach::ReadsOnly } else { TokenReach::Changes })
}

#[derive(serde::Deserialize)]
struct LabelValues {
    status: String,
    #[serde(default)]
    data: Option<Vec<String>>,
}

pub fn parse_label_values(body: &[u8]) -> Result<Vec<String>, SourceError> {
    bounded(body)?;
    let answer: LabelValues = json(body)?;
    if answer.status != "success" {
        return Err(SourceError::Failed { error_type: answer.status, error: String::new() });
    }
    bounded_values(answer.data.unwrap_or_default())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TempoTagValues {
    #[serde(default)]
    tag_values: Vec<TempoTagValue>,
}

#[derive(serde::Deserialize)]
struct TempoTagValue {
    value: String,
}

pub fn parse_tempo_tag_values(body: &[u8]) -> Result<Vec<String>, SourceError> {
    bounded(body)?;
    let answer: TempoTagValues = json(body)?;
    bounded_values(answer.tag_values.into_iter().map(|found| found.value).collect())
}

fn bounded_values(values: Vec<String>) -> Result<Vec<String>, SourceError> {
    if values.len() > LABEL_VALUES_MAX {
        return Err(SourceError::TooMany {
            what: "label values",
            count: values.len(),
            max: LABEL_VALUES_MAX,
        });
    }
    Ok(values)
}

pub type Labels = std::collections::BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub labels: Labels,
    pub points: Vec<(i64, f64)>,
}

#[derive(serde::Deserialize)]
struct MatrixItem {
    #[serde(default)]
    metric: Labels,
    #[serde(default)]
    values: Vec<(f64, String)>,
}

fn whole_seconds(seconds: f64) -> Result<i64, SourceError> {
    std::time::Duration::try_from_secs_f64(seconds)
        .ok()
        .and_then(|since_epoch| i64::try_from(since_epoch.as_secs()).ok())
        .ok_or_else(|| SourceError::InvalidTime { value: seconds.to_string() })
}

fn at_nanoseconds(text: &str) -> Result<time::OffsetDateTime, SourceError> {
    text.parse::<u64>()
        .ok()
        .and_then(|since_epoch| {
            time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(since_epoch)).ok()
        })
        .ok_or_else(|| SourceError::InvalidTime { value: text.to_owned() })
}

pub fn parse_matrix(body: &[u8]) -> Result<Vec<Series>, SourceError> {
    let data = data(body)?;
    if data.result_type != "matrix" {
        return Err(SourceError::UnexpectedResult { result_type: data.result_type });
    }
    let items: Vec<MatrixItem> = json_value(data.result)?;
    at_most("series", items.len(), SERIES_MAX)?;
    items
        .into_iter()
        .map(|item| {
            check_labels(&item.metric)?;
            let points = item
                .values
                .iter()
                .map(|(at, value)| Ok((whole_seconds(*at)?, parse_value(value)?)))
                .collect::<Result<_, SourceError>>()?;
            Ok(Series { labels: item.metric, points })
        })
        .collect()
}

fn at_most(what: &'static str, count: usize, max: usize) -> Result<(), SourceError> {
    if count > max {
        return Err(SourceError::TooMany { what, count, max });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamLine {
    pub service: Option<String>,
    pub at: time::OffsetDateTime,
    pub line: String,
}

#[derive(serde::Deserialize)]
struct LabelledStreamItem {
    #[serde(default)]
    stream: Labels,
    #[serde(default)]
    values: Vec<(String, String)>,
}

pub fn parse_stream_lines(body: &[u8]) -> Result<Vec<StreamLine>, SourceError> {
    let data = data(body)?;
    if data.result_type != "streams" {
        return Err(SourceError::UnexpectedResult { result_type: data.result_type });
    }
    let items: Vec<LabelledStreamItem> = json_value(data.result)?;
    at_most("log lines", items.iter().map(|item| item.values.len()).sum(), LINES_MAX)?;
    let mut lines = Vec::new();
    for item in items {
        let service = item.stream.get("service_name");
        for (at, line) in item.values {
            let at = at_nanoseconds(&at)?;
            lines.push(StreamLine { service: service.cloned(), at, line });
        }
    }
    lines.sort_by_key(|line| std::cmp::Reverse(line.at));
    Ok(lines)
}

#[derive(serde::Deserialize)]
struct SeriesLabels {
    status: String,
    #[serde(default)]
    data: Option<Vec<Labels>>,
}

pub fn parse_series_labels(body: &[u8]) -> Result<Vec<Labels>, SourceError> {
    bounded(body)?;
    let answer: SeriesLabels = json(body)?;
    if answer.status != "success" {
        return Err(SourceError::Failed { error_type: answer.status, error: String::new() });
    }
    let found = answer.data.unwrap_or_default();
    at_most("series", found.len(), SERIES_MAX)?;
    Ok(found)
}

#[derive(serde::Deserialize)]
struct MetricMetadata {
    #[serde(default)]
    data: std::collections::BTreeMap<String, Vec<MetricType>>,
}

#[derive(serde::Deserialize)]
struct MetricType {
    #[serde(rename = "type")]
    kind: String,
}

pub fn parse_metric_types(
    body: &[u8],
) -> Result<std::collections::BTreeMap<String, String>, SourceError> {
    bounded(body)?;
    let answer: MetricMetadata = json(body)?;
    Ok(answer
        .data
        .into_iter()
        .filter_map(|(name, kinds)| Some((name, kinds.into_iter().next()?.kind)))
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub trace_id: String,
    pub span_id: String,
    pub service: String,
    pub name: String,
    pub started_at: time::OffsetDateTime,
    pub duration_ns: u64,
    pub attributes: Labels,
}

#[derive(serde::Deserialize)]
struct SpanSearch {
    #[serde(default)]
    traces: Vec<SpanSearchTrace>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpanSearchTrace {
    #[serde(rename = "traceID")]
    trace_id: String,
    #[serde(default)]
    span_sets: Vec<SpanSet>,
}

#[derive(serde::Deserialize)]
struct SpanSet {
    #[serde(default)]
    spans: Vec<RawSpan>,
    #[serde(default)]
    matched: usize,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSpan {
    #[serde(rename = "spanID")]
    span_id: String,
    #[serde(default)]
    name: String,
    start_time_unix_nano: String,
    duration_nanos: String,
    #[serde(default)]
    attributes: Vec<RawAttribute>,
}

#[derive(serde::Deserialize)]
struct RawAttribute {
    key: String,
    #[serde(default)]
    value: serde_json::Map<String, serde_json::Value>,
}

fn attribute_text(value: &serde_json::Map<String, serde_json::Value>) -> String {
    match value.values().next() {
        None => String::new(),
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundSpans {
    pub traces: usize,
    pub more_spans: bool,
    pub spans: Vec<Span>,
}

pub fn parse_spans(body: &[u8]) -> Result<FoundSpans, SourceError> {
    bounded(body)?;
    let answer: SpanSearch = json(body)?;
    at_most("traces", answer.traces.len(), TRACES_MAX)?;
    let traces = answer.traces.len();
    let more_spans = answer
        .traces
        .iter()
        .flat_map(|trace| &trace.span_sets)
        .any(|set| set.matched > set.spans.len());
    let mut spans = Vec::new();
    for trace in answer.traces {
        for raw in trace.span_sets.into_iter().flat_map(|set| set.spans) {
            let mut attributes: Labels = raw
                .attributes
                .iter()
                .map(|attribute| (attribute.key.clone(), attribute_text(&attribute.value)))
                .collect();
            spans.push(Span {
                trace_id: trace.trace_id.clone(),
                span_id: raw.span_id,
                service: attributes.remove("service.name").unwrap_or_default(),
                name: raw.name,
                started_at: at_nanoseconds(&raw.start_time_unix_nano)?,
                duration_ns: raw
                    .duration_nanos
                    .parse()
                    .map_err(|_| SourceError::InvalidValue { value: raw.duration_nanos.clone() })?,
                attributes,
            });
        }
    }
    Ok(FoundSpans { traces, more_spans, spans })
}
