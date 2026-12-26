pub const WINDOW_SECONDS_DEFAULT: u32 = 3_600;
pub const WINDOW_SECONDS_MIN: u32 = 60;
pub const WINDOW_SECONDS_MAX: u32 = 7 * 24 * 3_600;
pub const STEP_SECONDS_MIN: u32 = 15;
pub const POINTS_PER_SERIES_MAX: u32 = 250;
pub const SERIES_DEFAULT: u16 = 20;
pub const SERIES_MAX: u16 = 50;
pub const LINES_DEFAULT: u16 = 50;
pub const LINES_MAX: u16 = 200;
pub const TRACES_DEFAULT: u16 = 20;
pub const TRACES_MAX: u16 = 50;
pub const SPANS_PER_TRACE_MAX: u16 = 10;
pub const SIGNALS_DEFAULT: u16 = 50;
pub const SIGNALS_MAX: u16 = 100;
pub const SERIES_DESCRIBED_MAX: u16 = 5_000;
pub const TRACES_SAMPLED_MAX: u16 = 200;
pub const LABELS_MAX: usize = 32;
pub const LABEL_BYTES_MAX: usize = 256;
pub const LINE_BYTES_MAX: usize = 2_048;
pub const REASON_BYTES_MAX: usize = 512;
pub const RESULT_BYTES_MAX: usize = 65_536;

const POINTS_PER_SERIES_DEFAULT: u32 = 120;
const POINT_OVERHEAD_BYTES: usize = 16;

const _: () = assert!(SERIES_DEFAULT <= SERIES_MAX);
const _: () = assert!(LINES_DEFAULT <= LINES_MAX);
const _: () = assert!(TRACES_DEFAULT <= TRACES_MAX);
const _: () = assert!(SIGNALS_DEFAULT <= SIGNALS_MAX);
const _: () = assert!(LINE_BYTES_MAX < RESULT_BYTES_MAX);
const _: () =
    assert!(sentinel::scope::QUERY_BYTES_MAX == database::types::mcp::SIGNAL_QUERY_BYTES_MAX);
const _: () = assert!(WINDOW_SECONDS_MAX / POINTS_PER_SERIES_DEFAULT > STEP_SECONDS_MIN);
const _: () = assert!(POINTS_PER_SERIES_DEFAULT <= POINTS_PER_SERIES_MAX);

pub type Labels = std::collections::BTreeMap<String, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    start: time::OffsetDateTime,
    end: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidWindow(&'static str);

impl std::fmt::Display for InvalidWindow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for InvalidWindow {}

impl Window {
    pub fn ending(
        end: Option<time::OffsetDateTime>,
        seconds: Option<u32>,
        now: time::OffsetDateTime,
    ) -> Result<Self, InvalidWindow> {
        let seconds = seconds.unwrap_or(WINDOW_SECONDS_DEFAULT);
        if !(WINDOW_SECONDS_MIN..=WINDOW_SECONDS_MAX).contains(&seconds) {
            return Err(InvalidWindow("window_seconds must be in 60..=604800"));
        }
        let end = end.unwrap_or(now);
        if end > now {
            return Err(InvalidWindow("end must not be in the future"));
        }
        let end = end.to_offset(time::UtcOffset::UTC);
        let end = end - time::Duration::nanoseconds(i64::from(end.nanosecond()));
        let start = end
            .checked_sub(time::Duration::seconds(i64::from(seconds)))
            .filter(|start| start.unix_timestamp() >= 0)
            .ok_or(InvalidWindow("the window must start after 1970"))?;
        assert!(start < end);
        Ok(Self { start, end })
    }

    #[must_use]
    pub const fn start(&self) -> time::OffsetDateTime {
        self.start
    }

    #[must_use]
    pub const fn end(&self) -> time::OffsetDateTime {
        self.end
    }

    fn last_moment(self) -> Self {
        Self { start: self.end - time::Duration::SECOND, end: self.end }
    }

    fn seconds(&self) -> u32 {
        u32::try_from((self.end - self.start).whole_seconds())
            .unwrap_or_else(|_| unreachable!("a window is 60..=604800 seconds"))
    }

    pub fn step(&self, asked: Option<u32>) -> Result<std::num::NonZeroU32, InvalidStep> {
        let intervals_max = POINTS_PER_SERIES_MAX - 1;
        let least = self.seconds().div_ceil(intervals_max).max(STEP_SECONDS_MIN);
        let step = asked.unwrap_or_else(|| {
            self.seconds().div_ceil(POINTS_PER_SERIES_DEFAULT).max(STEP_SECONDS_MIN)
        });
        std::num::NonZeroU32::new(step)
            .filter(|step| (least..=self.seconds()).contains(&step.get()))
            .ok_or(InvalidStep { least, most: self.seconds() })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidStep {
    least: u32,
    most: u32,
}

impl std::fmt::Display for InvalidStep {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { least, most } = self;
        write!(
            formatter,
            "step_seconds must be in {least}..={most} for this window: a series has at most \
             {POINTS_PER_SERIES_MAX} points"
        )
    }
}

impl std::error::Error for InvalidStep {}

#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    pub target: crate::data_sources::Target<'a>,
    pub uid: &'a database::types::data_sources::DataSourceFeedUid,
    pub window: Window,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    Failed(crate::data_sources::Failure),
    Rejected(String),
    TooLarge,
}

pub type Reading<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T, Unread>> + Send + 'a>>;

pub type MetricTypes = std::collections::BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq)]
pub struct DescribedSeries {
    pub series: Vec<Labels>,
    pub types: MetricTypes,
}

pub trait SignalReader: Send + Sync + 'static {
    fn metric_names<'a>(
        &'a self,
        place: Place<'a>,
        scoped: &'a sentinel::scope::ScopedPromql,
    ) -> Reading<'a, Vec<String>>;

    fn described_series<'a>(
        &'a self,
        place: Place<'a>,
        scoped: &'a sentinel::scope::ScopedPromql,
        limit: u32,
    ) -> Reading<'a, DescribedSeries>;

    fn metrics<'a>(
        &'a self,
        place: Place<'a>,
        scoped: &'a sentinel::scope::ScopedPromql,
        step: std::num::NonZeroU32,
        limit: u32,
    ) -> Reading<'a, Vec<sentinel::sources::Series>>;

    fn log_streams<'a>(
        &'a self,
        place: Place<'a>,
        scoped: &'a sentinel::scope::ScopedLogql,
    ) -> Reading<'a, Vec<Labels>>;

    fn log_lines<'a>(
        &'a self,
        place: Place<'a>,
        scoped: &'a sentinel::scope::ScopedLogql,
        limit: u32,
    ) -> Reading<'a, Vec<sentinel::sources::StreamLine>>;

    fn log_counts<'a>(
        &'a self,
        place: Place<'a>,
        scoped: &'a sentinel::scope::ScopedLogql,
        counted: std::time::Duration,
        step: std::num::NonZeroU32,
    ) -> Reading<'a, Vec<sentinel::sources::Series>>;

    fn spans<'a>(
        &'a self,
        place: Place<'a>,
        scoped: &'a sentinel::scope::ScopedTraceql,
        traces: u32,
        spans_per_trace: u32,
    ) -> Reading<'a, sentinel::sources::FoundSpans>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalKind {
    Metrics,
    Logs,
    Traces,
}

impl SignalKind {
    pub(crate) const fn feed_type(self) -> database::types::data_sources::DataSourceFeedType {
        match self {
            Self::Metrics => database::types::data_sources::DataSourceFeedType::Prometheus,
            Self::Logs => database::types::data_sources::DataSourceFeedType::Loki,
            Self::Traces => database::types::data_sources::DataSourceFeedType::Tempo,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cut {
    Series,
    Lines,
    LineBytes,
    Traces,
    SpansPerTrace,
    Labels,
    LabelBytes,
    ResultBytes,
}

impl Cut {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Series => "series",
            Self::Lines => "lines",
            Self::LineBytes => "line_bytes",
            Self::Traces => "traces",
            Self::SpansPerTrace => "spans_per_trace",
            Self::Labels => "labels",
            Self::LabelBytes => "label_bytes",
            Self::ResultBytes => "result_bytes",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    NoMapping,
    MappingDisabled,
    NoMappedService,
    Feed(crate::observability::UnusableFeed),
    FeedOfAnotherType(database::types::data_sources::DataSourceFeedType),
    DataSourceDisabled,
    TokenUnreadable,
    Query(sentinel::scope::Refused),
    DataSource(crate::data_sources::Failure),
    Rejected(String),
    TooLarge,
}

impl Refusal {
    #[must_use]
    pub const fn may_pass(&self) -> bool {
        match self {
            Self::NoMapping
            | Self::MappingDisabled
            | Self::DataSourceDisabled
            | Self::TokenUnreadable
            | Self::DataSource(_) => true,
            Self::NoMappedService
            | Self::Feed(_)
            | Self::FeedOfAnotherType(_)
            | Self::Query(_)
            | Self::Rejected(_)
            | Self::TooLarge => false,
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoMapping => formatter.write_str(
                "the project has no observability mapping, so no signal is known to be its own",
            ),
            Self::MappingDisabled => {
                formatter.write_str("the project's observability mapping is disabled")
            },
            Self::NoMappedService => formatter.write_str(
                "the project's observability mapping names no service, so no signal is known to \
                 be its own",
            ),
            Self::Feed(error) => write!(formatter, "{error}"),
            Self::FeedOfAnotherType(wanted) => {
                write!(formatter, "feed_public_id must name a {} feed", wanted.label())
            },
            Self::DataSourceDisabled => formatter.write_str("the feed's data source is disabled"),
            Self::TokenUnreadable => {
                formatter.write_str("the data source's stored credentials can't be read")
            },
            Self::Query(refused) => write!(formatter, "query refused: {refused}"),
            Self::DataSource(failure) => write!(formatter, "the data source failed: {failure}"),
            Self::Rejected(reason) => {
                write!(formatter, "the data source rejected the query: {reason}")
            },
            Self::TooLarge => formatter.write_str(
                "the data source's answer is too large to read: narrow the query or the window",
            ),
        }
    }
}

impl std::error::Error for Refusal {}

impl From<sentinel::scope::Refused> for Refusal {
    fn from(refused: sentinel::scope::Refused) -> Self {
        Self::Query(refused)
    }
}

impl From<Unread> for Refusal {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::Failed(failure) => Self::DataSource(failure),
            Unread::Rejected(reason) => {
                Self::Rejected(clipped(&sentinel::redact::redact(&reason).text, REASON_BYTES_MAX))
            },
            Unread::TooLarge => Self::TooLarge,
        }
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome<T> {
    Read(T),
    Refused(Refusal),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asker {
    pub token_id: database::types::McpTokenId,
    pub project_id: database::types::ProjectId,
}

#[derive(Clone, Copy)]
pub struct Garimpo<'a> {
    pub pool: &'a database::Pool,
    pub cipher: &'a seal::Cipher,
    pub reader: &'a dyn SignalReader,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedUsed {
    pub public_id: database::types::Uuidv7,
    pub data_source: database::types::data_sources::DataSourceName,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub found: usize,
    pub cuts: std::collections::BTreeSet<Cut>,
    pub redacted: usize,
    pub bytes: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answered<T> {
    pub result_id: database::types::Uuidv7,
    pub feed: FeedUsed,
    pub window: Window,
    pub page: Page<T>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricSeries {
    pub labels: Labels,
    pub points: Vec<(i64, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub at: time::OffsetDateTime,
    pub service: Option<String>,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpanFound {
    pub trace_id: String,
    pub span_id: String,
    pub service: String,
    pub name: String,
    pub started_at: time::OffsetDateTime,
    pub duration_ns: u64,
    pub attributes: Labels,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricSignal {
    pub name: String,
    pub metric_type: Option<String>,
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SpanSignal {
    pub service: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Signals {
    Metrics(Page<MetricSignal>),
    Logs(Page<Labels>),
    Traces(Page<SpanSignal>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub feed: FeedUsed,
    pub window: Window,
    pub signals: Signals,
    pub total: usize,
    pub next_offset: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListRequest {
    pub kind: SignalKind,
    pub feed: crate::observability::FeedChoice,
    pub window: Window,
    pub offset: usize,
    pub limit: std::num::NonZeroU16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryRequest {
    pub feed: crate::observability::FeedChoice,
    pub window: Window,
    pub query: database::types::mcp::SignalQueryText,
    pub limit: std::num::NonZeroU16,
}

pub(crate) enum ScopedQuery {
    Metrics(sentinel::scope::ScopedPromql),
    Logs(sentinel::scope::ScopedLogql),
    Traces(sentinel::scope::ScopedTraceql),
}

impl ScopedQuery {
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Metrics(scoped) => scoped.as_str(),
            Self::Logs(scoped) => scoped.as_str(),
            Self::Traces(scoped) => scoped.as_str(),
        }
    }
}

pub(crate) struct ProjectScope {
    project_slug: database::types::ProjectSlug,
    mapping: database::queries::observability::ProjectObservabilityRow,
    services: Vec<database::types::observability::ObservabilityServiceName>,
}

impl ProjectScope {
    pub(crate) async fn of(
        connection: &mut database::ReadConnection<'_>,
        project_id: database::types::ProjectId,
    ) -> Result<Result<Self, Refusal>, database::Error> {
        let project =
            database::queries::mcp_read::get_project_ref_by_id(connection, project_id).await?;
        let mapping =
            database::queries::observability::get_project_observability(connection, project_id)
                .await?;
        let Some(mapping) = mapping else {
            return Ok(Err(Refusal::NoMapping));
        };
        if !mapping.enabled {
            return Ok(Err(Refusal::MappingDisabled));
        }
        let services = mapping.service_names_list();
        if services.is_empty() {
            return Ok(Err(Refusal::NoMappedService));
        }
        Ok(Ok(Self { project_slug: project.slug, mapping, services }))
    }

    fn service_names(&self) -> Vec<&str> {
        self.services
            .iter()
            .map(database::types::observability::ObservabilityServiceName::as_str)
            .collect()
    }

    fn metrics(&self) -> Result<sentinel::scope::MetricsScope, sentinel::scope::Refused> {
        let groups = [self.project_slug.as_str(), self.mapping.namespace.as_str()];
        sentinel::scope::MetricsScope::new(&self.service_names(), &groups)
    }

    fn logs(&self) -> Result<sentinel::scope::LogScope, sentinel::scope::Refused> {
        if let Some(selector) = &self.mapping.loki_selector {
            return sentinel::scope::LogScope::from_selector(selector.as_str());
        }
        sentinel::scope::LogScope::new(self.mapping.namespace.as_str(), &self.service_names())
    }

    fn traces(&self) -> Result<sentinel::scope::TraceScope, sentinel::scope::Refused> {
        match &self.mapping.tempo_service {
            Some(service) => sentinel::scope::TraceScope::new(&[service.as_str()]),
            None => sentinel::scope::TraceScope::new(&self.service_names()),
        }
    }

    pub(crate) fn probe(
        &self,
        kind: SignalKind,
        query: &str,
    ) -> Result<ScopedQuery, sentinel::scope::Refused> {
        match kind {
            SignalKind::Metrics => {
                self.metrics()?.scope(query, BACKTEST_SECONDS).map(ScopedQuery::Metrics)
            },
            SignalKind::Logs => {
                let scope = self.logs()?;
                scope.scope(scope.pipeline_of(query)).map(ScopedQuery::Logs)
            },
            SignalKind::Traces => {
                let scope = self.traces()?;
                scope.scope(scope.filter_of(query)).map(ScopedQuery::Traces)
            },
        }
    }
}

struct Grounds {
    scope: ProjectScope,
    feed: database::queries::data_sources::FeedRef,
    base_url: database::types::data_sources::DataSourceBaseUrl,
    token: crate::data_sources::Token,
}

impl Grounds {
    async fn of(
        garimpo: Garimpo<'_>,
        project_id: database::types::ProjectId,
        kind: SignalKind,
        choice: crate::observability::FeedChoice,
    ) -> Result<Result<Self, Refusal>, database::Error> {
        let found = garimpo
            .pool
            .read(async move |connection| {
                let scope = match ProjectScope::of(connection, project_id).await? {
                    Ok(scope) => scope,
                    Err(refusal) => return Ok(Err(refusal)),
                };
                let feed = match feed_for(connection, kind.feed_type(), choice).await? {
                    Ok(feed) => feed,
                    Err(refusal) => return Ok(Err(refusal)),
                };
                let sealed = database::queries::data_sources::get_sealed_connection(
                    connection,
                    feed.source.public_id,
                )
                .await?;
                let Some(sealed) = sealed else {
                    unreachable!("a feed's data source exists in the same snapshot");
                };
                Ok(Ok((scope, feed, sealed)))
            })
            .await?;
        let (scope, feed, sealed) = match found {
            Ok(found) => found,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let token = match crate::data_sources::open_token(garimpo.cipher, &sealed) {
            Ok(token) => token,
            Err(error) => {
                tracing::error!(%error, "a data source's token doesn't open");
                return Ok(Err(Refusal::TokenUnreadable));
            },
        };
        Ok(Ok(Self { scope, feed, base_url: sealed.base_url, token }))
    }

    fn place(&self, window: Window) -> Place<'_> {
        let target = crate::data_sources::Target { base_url: &self.base_url, token: &self.token };
        Place { target, uid: &self.feed.feed.uid, window }
    }

    fn feed_used(&self) -> FeedUsed {
        FeedUsed { public_id: self.feed.feed.public_id, data_source: self.feed.source.name.clone() }
    }
}

async fn feed_for(
    connection: &mut database::ReadConnection<'_>,
    wanted: database::types::data_sources::DataSourceFeedType,
    choice: crate::observability::FeedChoice,
) -> Result<Result<database::queries::data_sources::FeedRef, Refusal>, database::Error> {
    let public_id = match choice {
        crate::observability::FeedChoice::Default => {
            let only = crate::observability::only_feed(connection, wanted).await?;
            return Ok(only.map_err(Refusal::Feed));
        },
        crate::observability::FeedChoice::PublicId(public_id) => public_id,
    };
    let found = database::queries::data_sources::get_feed(connection, public_id).await?;
    let Some(found) = found else {
        return Ok(Err(Refusal::Feed(crate::observability::UnusableFeed::NotFound)));
    };
    Ok(if found.feed.feed_type != wanted {
        Err(Refusal::FeedOfAnotherType(wanted))
    } else if !found.source.enabled {
        Err(Refusal::DataSourceDisabled)
    } else if found.feed.missing_since.is_some() {
        Err(Refusal::Feed(crate::observability::UnusableFeed::Missing(found.feed.uid)))
    } else {
        Ok(found)
    })
}

fn clipped(text: &str, bytes_max: usize) -> String {
    text[..text.floor_char_boundary(bytes_max)].to_owned()
}

struct Cleaner {
    cuts: std::collections::BTreeSet<Cut>,
    redacted: usize,
    bytes: usize,
}

impl Cleaner {
    const fn new() -> Self {
        Self { cuts: std::collections::BTreeSet::new(), redacted: 0, bytes: 0 }
    }

    fn clip(&mut self, redaction: sentinel::redact::Redaction, max: usize, cut: Cut) -> String {
        self.redacted += redaction.count;
        if redaction.text.len() <= max {
            return redaction.text;
        }
        self.cuts.insert(cut);
        clipped(&redaction.text, max)
    }

    fn name(&mut self, text: &str) -> String {
        self.clip(sentinel::redact::redact(text), LABEL_BYTES_MAX, Cut::LabelBytes)
    }

    fn labels(&mut self, labels: &Labels) -> Labels {
        if labels.len() > LABELS_MAX {
            self.cuts.insert(Cut::Labels);
        }
        labels
            .iter()
            .take(LABELS_MAX)
            .map(|(name, value)| {
                let value = sentinel::redact::redact_named(name, value);
                (self.name(name), self.clip(value, LABEL_BYTES_MAX, Cut::LabelBytes))
            })
            .collect()
    }

    fn fits(&mut self, bytes: usize) -> bool {
        if self.bytes + bytes > RESULT_BYTES_MAX {
            self.cuts.insert(Cut::ResultBytes);
            return false;
        }
        self.bytes += bytes;
        true
    }

    fn page<T>(self, items: Vec<T>) -> Page<T> {
        assert!(self.bytes <= RESULT_BYTES_MAX);
        Page {
            found: items.len(),
            items,
            cuts: self.cuts,
            redacted: self.redacted,
            bytes: self.bytes,
        }
    }
}

fn labels_bytes(labels: &Labels) -> usize {
    labels.iter().map(|(name, value)| name.len() + value.len()).sum()
}

fn value_text(value: f64) -> String {
    if value.is_infinite() {
        return if value.is_sign_positive() { "+Inf" } else { "-Inf" }.to_owned();
    }
    value.to_string()
}

fn metrics_page(found: Vec<sentinel::sources::Series>, limit: usize) -> Page<MetricSeries> {
    let mut cleaner = Cleaner::new();
    if found.len() > limit {
        cleaner.cuts.insert(Cut::Series);
    }
    let points_max = usize::try_from(POINTS_PER_SERIES_MAX).unwrap_or(usize::MAX);
    let mut kept = Vec::new();
    for series in found.into_iter().take(limit) {
        let points: Vec<(i64, String)> = series
            .points
            .iter()
            .take(points_max)
            .map(|(at, value)| (*at, value_text(*value)))
            .collect();
        let labels = cleaner.labels(&series.labels);
        let points_bytes: usize =
            points.iter().map(|(_, value)| value.len() + POINT_OVERHEAD_BYTES).sum();
        if !cleaner.fits(labels_bytes(&labels) + points_bytes) {
            break;
        }
        kept.push(MetricSeries { labels, points });
    }
    cleaner.page(kept)
}

fn logs_page(found: Vec<sentinel::sources::StreamLine>, limit: usize) -> Page<LogLine> {
    let mut cleaner = Cleaner::new();
    if found.len() > limit {
        cleaner.cuts.insert(Cut::Lines);
    }
    let lines_found = found.len().min(limit);
    let mut kept = Vec::new();
    for found in found.into_iter().take(limit) {
        let line =
            cleaner.clip(sentinel::redact::redact(&found.line), LINE_BYTES_MAX, Cut::LineBytes);
        let service = found.service.map(|service| cleaner.name(&service));
        if !cleaner.fits(line.len() + service.as_ref().map_or(0, String::len)) {
            break;
        }
        kept.push(LogLine { at: found.at, service, line });
    }
    Page { found: lines_found, ..cleaner.page(kept) }
}

fn spans_page(
    found: sentinel::sources::FoundSpans,
    scope: &sentinel::scope::TraceScope,
    limit: usize,
) -> Page<SpanFound> {
    let mut cleaner = Cleaner::new();
    if found.traces > limit {
        cleaner.cuts.insert(Cut::Traces);
    }
    if found.more_spans {
        cleaner.cuts.insert(Cut::SpansPerTrace);
    }
    let mut traces = std::collections::BTreeSet::new();
    let mut kept = Vec::new();
    for span in found.spans {
        if !scope.holds(&span.service) {
            continue;
        }
        traces.insert(span.trace_id.clone());
        if traces.len() > limit {
            break;
        }
        let name = cleaner.name(&span.name);
        let attributes = cleaner.labels(&span.attributes);
        if !cleaner.fits(
            span.trace_id.len()
                + span.span_id.len()
                + span.service.len()
                + name.len()
                + labels_bytes(&attributes),
        ) {
            break;
        }
        kept.push(SpanFound {
            trace_id: span.trace_id,
            span_id: span.span_id,
            service: span.service,
            name,
            started_at: span.started_at,
            duration_ns: span.duration_ns,
            attributes,
        });
    }
    cleaner.page(kept)
}

async fn answered<T>(
    garimpo: Garimpo<'_>,
    asker: Asker,
    grounds: &Grounds,
    signal: database::queries::signal_queries::Signal,
    request: QueryRequest,
    page: Page<T>,
) -> Result<Outcome<Answered<T>>, database::Error> {
    let window = request.window;
    let record = database::queries::signal_queries::NewSignalQuery {
        token_id: asker.token_id,
        project_id: asker.project_id,
        feed_id: grounds.feed.feed.id,
        signal,
        query: request.query,
        window_start: window.start,
        window_end: window.end,
    };
    let result_id = garimpo
        .pool
        .write(async move |connection| {
            database::queries::signal_queries::record(connection, &record).await
        })
        .await?;
    let feed = grounds.feed_used();
    Ok(Outcome::Read(Answered { result_id, feed, window, page }))
}

macro_rules! or_refuse {
    ($result:expr) => {
        match $result {
            Ok(value) => value,
            Err(refusal) => return Ok(Outcome::Refused(refusal.into())),
        }
    };
}

fn one_more(limit: std::num::NonZeroU16) -> u32 {
    u32::from(limit.get()) + 1
}

pub async fn query_metrics(
    garimpo: Garimpo<'_>,
    asker: Asker,
    request: QueryRequest,
    step: std::num::NonZeroU32,
) -> Result<Outcome<Answered<MetricSeries>>, database::Error> {
    assert!(request.limit.get() <= SERIES_MAX);
    let kind = SignalKind::Metrics;
    let grounds = or_refuse!(Grounds::of(garimpo, asker.project_id, kind, request.feed).await?);
    let scope = or_refuse!(grounds.scope.metrics());
    let scoped = or_refuse!(scope.scope(&request.query, request.window.seconds()));
    let place = grounds.place(request.window);
    let limit = one_more(request.limit);
    let found = or_refuse!(garimpo.reader.metrics(place, &scoped, step, limit).await);
    let page = metrics_page(found, usize::from(request.limit.get()));
    let step = i32::try_from(step.get())
        .ok()
        .and_then(|step| database::types::PositiveInteger::try_from(step).ok())
        .unwrap_or_else(|| unreachable!("a step is at most {WINDOW_SECONDS_MAX} seconds"));
    let signal = database::queries::signal_queries::Signal::Metrics { step };
    answered(garimpo, asker, &grounds, signal, request, page).await
}

pub async fn query_logs(
    garimpo: Garimpo<'_>,
    asker: Asker,
    request: QueryRequest,
) -> Result<Outcome<Answered<LogLine>>, database::Error> {
    assert!(request.limit.get() <= LINES_MAX);
    let grounds =
        or_refuse!(Grounds::of(garimpo, asker.project_id, SignalKind::Logs, request.feed).await?);
    let scoped = or_refuse!(grounds.scope.logs().and_then(|scope| scope.scope(&request.query)));
    let place = grounds.place(request.window);
    let limit = one_more(request.limit);
    let found = or_refuse!(garimpo.reader.log_lines(place, &scoped, limit).await);
    let page = logs_page(found, usize::from(request.limit.get()));
    let signal = database::queries::signal_queries::Signal::Logs;
    answered(garimpo, asker, &grounds, signal, request, page).await
}

pub async fn query_traces(
    garimpo: Garimpo<'_>,
    asker: Asker,
    request: QueryRequest,
) -> Result<Outcome<Answered<SpanFound>>, database::Error> {
    assert!(request.limit.get() <= TRACES_MAX);
    let kind = SignalKind::Traces;
    let grounds = or_refuse!(Grounds::of(garimpo, asker.project_id, kind, request.feed).await?);
    let scope = or_refuse!(grounds.scope.traces());
    let scoped = or_refuse!(scope.scope(&request.query));
    let place = grounds.place(request.window);
    let limit = one_more(request.limit);
    let spans = u32::from(SPANS_PER_TRACE_MAX);
    let found = or_refuse!(garimpo.reader.spans(place, &scoped, limit, spans).await);
    let page = spans_page(found, &scope, usize::from(request.limit.get()));
    let signal = database::queries::signal_queries::Signal::Traces;
    answered(garimpo, asker, &grounds, signal, request, page).await
}

struct Slice<T> {
    items: Vec<T>,
    total: usize,
}

impl<T> Slice<T> {
    fn of(all: std::collections::BTreeSet<T>, request: &ListRequest) -> Self {
        let total = all.len();
        let limit = usize::from(request.limit.get());
        Self { items: all.into_iter().skip(request.offset).take(limit).collect(), total }
    }
}

async fn list_metrics(
    garimpo: Garimpo<'_>,
    grounds: &Grounds,
    request: &ListRequest,
) -> Result<(Signals, usize), Refusal> {
    let place = grounds.place(request.window);
    let scope = grounds.scope.metrics()?;
    let names = garimpo.reader.metric_names(place, &scope.everything()?).await?;
    let Slice { items: names, total } = Slice::of(names.into_iter().collect(), request);
    let mut cleaner = Cleaner::new();
    if names.is_empty() {
        return Ok((Signals::Metrics(cleaner.page(Vec::new())), total));
    }
    let scoped = scope.metrics_named(&names)?;
    let limit = u32::from(SERIES_DESCRIBED_MAX);
    let described = garimpo.reader.described_series(place, &scoped, limit).await?;
    if described.series.len() >= usize::from(SERIES_DESCRIBED_MAX) {
        cleaner.cuts.insert(Cut::Series);
    }
    let mut labels: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
        std::collections::BTreeMap::new();
    for series in &described.series {
        if let Some(name) = series.get("__name__") {
            let of_metric = labels.entry(name).or_default();
            of_metric
                .extend(series.keys().map(String::as_str).filter(|label| *label != "__name__"));
        }
    }
    let mut kept = Vec::new();
    for name in &names {
        let found = labels.remove(name.as_str()).unwrap_or_default();
        if found.len() > LABELS_MAX {
            cleaner.cuts.insert(Cut::Labels);
        }
        let labels: Vec<String> =
            found.into_iter().take(LABELS_MAX).map(|label| cleaner.name(label)).collect();
        let metric_type = described.types.get(name).map(|metric_type| cleaner.name(metric_type));
        let name = cleaner.name(name);
        let bytes = name.len()
            + metric_type.as_ref().map_or(0, String::len)
            + labels.iter().map(String::len).sum::<usize>();
        if !cleaner.fits(bytes) {
            break;
        }
        kept.push(MetricSignal { name, metric_type, labels });
    }
    Ok((Signals::Metrics(cleaner.page(kept)), total))
}

async fn list_logs(
    garimpo: Garimpo<'_>,
    grounds: &Grounds,
    request: &ListRequest,
) -> Result<(Signals, usize), Refusal> {
    let scoped = grounds.scope.logs()?.everything()?;
    let found = garimpo.reader.log_streams(grounds.place(request.window), &scoped).await?;
    let Slice { items, total } = Slice::of(found.into_iter().collect(), request);
    let mut cleaner = Cleaner::new();
    let mut kept = Vec::new();
    for stream in items {
        let labels = cleaner.labels(&stream);
        if !cleaner.fits(labels_bytes(&labels)) {
            break;
        }
        kept.push(labels);
    }
    Ok((Signals::Logs(cleaner.page(kept)), total))
}

async fn list_traces(
    garimpo: Garimpo<'_>,
    grounds: &Grounds,
    request: &ListRequest,
) -> Result<(Signals, usize), Refusal> {
    let scope = grounds.scope.traces()?;
    let scoped = scope.scope("")?;
    let traces = u32::from(TRACES_SAMPLED_MAX);
    let spans = u32::from(SPANS_PER_TRACE_MAX);
    let place = grounds.place(request.window);
    let found = garimpo.reader.spans(place, &scoped, traces, spans).await?;
    let mut cleaner = Cleaner::new();
    if found.traces >= usize::from(TRACES_SAMPLED_MAX) {
        cleaner.cuts.insert(Cut::Traces);
    }
    if found.more_spans {
        cleaner.cuts.insert(Cut::SpansPerTrace);
    }
    let names = found
        .spans
        .into_iter()
        .filter(|span| scope.holds(&span.service))
        .map(|span| SpanSignal { service: span.service, name: span.name })
        .collect();
    let Slice { items, total } = Slice::of(names, request);
    let mut kept = Vec::new();
    for SpanSignal { service, name } in items {
        let name = cleaner.name(&name);
        if !cleaner.fits(service.len() + name.len()) {
            break;
        }
        kept.push(SpanSignal { service, name });
    }
    Ok((Signals::Traces(cleaner.page(kept)), total))
}

pub async fn list_signals(
    garimpo: Garimpo<'_>,
    asker: Asker,
    request: ListRequest,
) -> Result<Outcome<Listed>, database::Error> {
    assert!(request.limit.get() <= SIGNALS_MAX);
    let grounds =
        or_refuse!(Grounds::of(garimpo, asker.project_id, request.kind, request.feed).await?);
    let listed = match request.kind {
        SignalKind::Metrics => list_metrics(garimpo, &grounds, &request).await,
        SignalKind::Logs => list_logs(garimpo, &grounds, &request).await,
        SignalKind::Traces => list_traces(garimpo, &grounds, &request).await,
    };
    let (signals, total) = or_refuse!(listed);
    let returned = match &signals {
        Signals::Metrics(page) => page.items.len(),
        Signals::Logs(page) => page.items.len(),
        Signals::Traces(page) => page.items.len(),
    };
    let next = request.offset.saturating_add(returned);
    let next_offset = (returned > 0 && next < total).then_some(next);
    let feed = grounds.feed_used();
    Ok(Outcome::Read(Listed { feed, window: request.window, signals, total, next_offset }))
}

pub const BACKTEST_SECONDS: u32 = WINDOW_SECONDS_MAX;
const BACKTEST_STEP: std::num::NonZeroU32 = std::num::NonZeroU32::new(3_600).unwrap();
const BACKTEST_TRACE_SAMPLES: u32 = 14;
pub const CHART_POINTS_MAX: usize = 60;
const BACKTEST_SERIES_MAX: u32 = 500;

const _: () = assert!(BACKTEST_SECONDS / BACKTEST_STEP.get() < POINTS_PER_SERIES_MAX);
const _: () = assert!(BACKTEST_SECONDS.is_multiple_of(BACKTEST_TRACE_SAMPLES));

#[derive(Debug, Clone, Copy)]
pub struct Citation<'a> {
    pub result: &'a database::queries::signal_queries::Recorded,
    pub measure: database::types::analyses::EvidenceMeasure,
    pub series: &'a Labels,
}

fn cited_series<'a>(
    found: &'a [sentinel::sources::Series],
    wanted: &Labels,
) -> Option<&'a sentinel::sources::Series> {
    let mut matching = found.iter().filter(|series| {
        let shown = Cleaner::new().labels(&series.labels);
        wanted.iter().all(|(name, value)| shown.get(name) == Some(value))
    });
    let only = matching.next()?;
    matching.next().is_none().then_some(only)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Measurement {
    pub value: Option<f64>,
    pub points: Vec<(i64, f64)>,
    pub is_capped: bool,
    pub feed_id: database::types::DataSourceFeedId,
    pub scoped_query: String,
}

fn thinned(points: impl IntoIterator<Item = (i64, f64)>) -> Vec<(i64, f64)> {
    let points: Vec<(i64, f64)> =
        points.into_iter().filter(|(_, value)| value.is_finite()).collect();
    let every = points.len().div_ceil(CHART_POINTS_MAX).max(1);
    let skipped = points.len().saturating_sub(1) % every;
    let thinned: Vec<(i64, f64)> = points.into_iter().skip(skipped).step_by(every).collect();
    assert!(thinned.len() <= CHART_POINTS_MAX);
    thinned
}

fn on_grid(
    found: &[sentinel::sources::Series],
    window: Window,
    step: std::num::NonZeroU32,
) -> Vec<(i64, f64)> {
    let (start, step) = (window.start.unix_timestamp(), i64::from(step.get()));
    let mut grid: std::collections::BTreeMap<i64, f64> =
        (0..=i64::from(window.seconds()) / step).map(|index| (start + index * step, 0.0)).collect();
    for (at, value) in found.iter().flat_map(|series| &series.points) {
        let nearest = start + (at - start + step / 2).div_euclid(step) * step;
        if let Some(count) = grid.get_mut(&nearest).filter(|_| value.is_finite()) {
            *count = count.max(*value);
        }
    }
    grid.into_iter().collect()
}

fn chart_step(window: Window) -> std::num::NonZeroU32 {
    let points = u32::try_from(CHART_POINTS_MAX)
        .unwrap_or_else(|_| unreachable!("a chart has {CHART_POINTS_MAX} points"));
    std::num::NonZeroU32::new(window.seconds().div_ceil(points))
        .unwrap_or(std::num::NonZeroU32::MIN)
}

async fn charted_lines(
    garimpo: Garimpo<'_>,
    grounds: &Grounds,
    scoped: &sentinel::scope::ScopedLogql,
    window: Window,
) -> Vec<(i64, f64)> {
    let step = chart_step(window);
    let start = window.start + time::Duration::seconds(i64::from(step.get()));
    if start >= window.end {
        return Vec::new();
    }
    let charted = Window { start, end: window.end };
    let counted = std::time::Duration::from_secs(step.get().into());
    let counting = garimpo.reader.log_counts(grounds.place(charted), scoped, counted, step).await;
    match counting {
        Ok(found) => thinned(on_grid(&found, charted, step)),
        Err(unread) => {
            let refusal = Refusal::from(unread);
            tracing::info!(%refusal, "the lines of a cited query have no chart");
            Vec::new()
        },
    }
}

fn count_of(items: usize) -> f64 {
    u32::try_from(items).map_or(f64::INFINITY, f64::from)
}

fn measured(
    series: &sentinel::sources::Series,
    measure: database::types::analyses::EvidenceMeasure,
) -> Option<f64> {
    let values: Vec<f64> =
        series.points.iter().map(|(_, value)| *value).filter(|value| value.is_finite()).collect();
    let last = values.last().copied()?;
    match measure {
        database::types::analyses::EvidenceMeasure::Last => Some(last),
        database::types::analyses::EvidenceMeasure::Min => values.into_iter().reduce(f64::min),
        database::types::analyses::EvidenceMeasure::Max => values.into_iter().reduce(f64::max),
        database::types::analyses::EvidenceMeasure::Mean => {
            let count = count_of(values.len());
            Some(values.into_iter().sum::<f64>() / count).filter(|mean| mean.is_finite())
        },
        database::types::analyses::EvidenceMeasure::Lines
        | database::types::analyses::EvidenceMeasure::Spans
        | database::types::analyses::EvidenceMeasure::MaxDurationMs => None,
    }
}

pub async fn measure_again(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    citation: Citation<'_>,
) -> Result<Outcome<Measurement>, database::Error> {
    let Citation { result, measure, series } = citation;
    assert!(measure.measures(result.kind));
    let window = Window {
        start: result.window_start.to_offset(time::UtcOffset::UTC),
        end: result.window_end.to_offset(time::UtcOffset::UTC),
    };
    assert!(window.start < window.end);
    let feed = crate::observability::FeedChoice::PublicId(result.feed);
    let kind = SignalKind::of(result.kind);
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, kind, feed).await?);
    let place = grounds.place(window);
    let feed_id = grounds.feed.feed.id;
    let measurement = match kind {
        SignalKind::Metrics => {
            let step = result
                .step_seconds
                .and_then(|step| u32::try_from(*step).ok())
                .and_then(std::num::NonZeroU32::new)
                .unwrap_or_else(|| unreachable!("signal_queries_step_valid gives metrics a step"));
            let scope = or_refuse!(grounds.scope.metrics());
            let scoped = or_refuse!(scope.scope(&result.query, window.seconds()));
            let limit = u32::from(SERIES_MAX) + 1;
            let found = or_refuse!(garimpo.reader.metrics(place, &scoped, step, limit).await);
            let cited = cited_series(&found, series);
            Measurement {
                value: cited.and_then(|series| measured(series, measure)),
                points: cited.map_or_default(|series| thinned(series.points.iter().copied())),
                is_capped: false,
                feed_id,
                scoped_query: scoped.as_str().to_owned(),
            }
        },
        SignalKind::Logs => {
            let scoped =
                or_refuse!(grounds.scope.logs().and_then(|scope| scope.scope(&result.query)));
            let limit = u32::from(LINES_MAX);
            let found = or_refuse!(garimpo.reader.log_lines(place, &scoped, limit).await);
            let lines = found.len().min(usize::from(LINES_MAX));
            Measurement {
                value: Some(count_of(lines)),
                points: charted_lines(garimpo, &grounds, &scoped, window).await,
                is_capped: lines == usize::from(LINES_MAX),
                feed_id,
                scoped_query: scoped.as_str().to_owned(),
            }
        },
        SignalKind::Traces => {
            let scope = or_refuse!(grounds.scope.traces());
            let scoped = or_refuse!(scope.scope(&result.query));
            let traces = u32::from(TRACES_MAX);
            let spans = u32::from(SPANS_PER_TRACE_MAX);
            let found = or_refuse!(garimpo.reader.spans(place, &scoped, traces, spans).await);
            let is_capped = found.traces >= usize::from(TRACES_MAX);
            let page = spans_page(found, &scope, usize::from(TRACES_MAX));
            let value = if measure == database::types::analyses::EvidenceMeasure::Spans {
                Some(count_of(page.items.len()))
            } else {
                let longest = page.items.iter().map(|span| span.duration_ns).max();
                longest.map(|nanoseconds| {
                    std::time::Duration::from_nanos(nanoseconds).as_secs_f64() * 1_000.0
                })
            };
            Measurement {
                value,
                points: Vec::new(),
                is_capped,
                feed_id,
                scoped_query: scoped.as_str().to_owned(),
            }
        },
    };
    Ok(Outcome::Read(measurement))
}

pub async fn read_logs_again(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    feed: database::types::Uuidv7,
    results: &[database::queries::signal_queries::Recorded],
    read: &mut (dyn FnMut(&str) + Send),
) -> Result<Outcome<()>, database::Error> {
    let choice = crate::observability::FeedChoice::PublicId(feed);
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, SignalKind::Logs, choice).await?);
    let scope = or_refuse!(grounds.scope.logs());
    for result in results {
        assert_eq!((result.feed, SignalKind::of(result.kind)), (feed, SignalKind::Logs));
        let window = Window {
            start: result.window_start.to_offset(time::UtcOffset::UTC),
            end: result.window_end.to_offset(time::UtcOffset::UTC),
        };
        let scoped = or_refuse!(scope.scope(&result.query));
        let limit = u32::from(LINES_MAX);
        let found =
            or_refuse!(garimpo.reader.log_lines(grounds.place(window), &scoped, limit).await);
        for found in logs_page(found, usize::from(LINES_MAX)).items {
            read(&found.line);
        }
    }
    Ok(Outcome::Read(()))
}

const ONE_POINT: std::num::NonZeroU32 = std::num::NonZeroU32::new(60).unwrap();

fn latest_values(found: &[sentinel::sources::Series]) -> Vec<f64> {
    let latest = |series: &sentinel::sources::Series| {
        series.points.iter().rev().map(|(_, value)| *value).find(|value| value.is_finite())
    };
    found.iter().filter_map(latest).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Checked {
    Values(Vec<f64>),
    Quiet,
    Silent,
}

pub async fn check_metrics(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    query: &str,
    window: Window,
) -> Result<Outcome<Checked>, database::Error> {
    let feed = crate::observability::FeedChoice::Default;
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, SignalKind::Metrics, feed).await?);
    let scope = or_refuse!(grounds.scope.metrics());
    let scoped = or_refuse!(scope.scope(query, window.seconds()));
    let place = grounds.place(window.last_moment());
    let limit = u32::from(SERIES_MAX) + 1;
    let found = or_refuse!(garimpo.reader.metrics(place, &scoped, ONE_POINT, limit).await);
    let values = latest_values(&found);
    if !values.is_empty() {
        return Ok(Outcome::Read(Checked::Values(values)));
    }
    let Some(control) = or_refuse!(sentinel::scope::promql_reports(query)) else {
        return Ok(Outcome::Read(Checked::Silent));
    };
    let control = or_refuse!(scope.scope(&control, window.seconds()));
    let reported = or_refuse!(garimpo.reader.metrics(place, &control, ONE_POINT, 1).await);
    let has_data = !latest_values(&reported).is_empty();
    Ok(Outcome::Read(if has_data { Checked::Quiet } else { Checked::Silent }))
}

pub async fn check_logs(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    pipeline: &str,
    window: Window,
) -> Result<Outcome<Checked>, database::Error> {
    let feed = crate::observability::FeedChoice::Default;
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, SignalKind::Logs, feed).await?);
    let scope = or_refuse!(grounds.scope.logs());
    let scoped = or_refuse!(scope.scope(pipeline));
    let place = grounds.place(window.last_moment());
    let counted = std::time::Duration::from_secs((window.seconds() - 1).into());
    let found = or_refuse!(garimpo.reader.log_counts(place, &scoped, counted, ONE_POINT).await);
    let count: f64 = latest_values(&found).into_iter().sum();
    Ok(Outcome::Read(or_refuse!(counted_lines(garimpo, &grounds, window, count).await)))
}

async fn counted_lines(
    garimpo: Garimpo<'_>,
    grounds: &Grounds,
    window: Window,
    count: f64,
) -> Result<Checked, Refusal> {
    if count > 0.0 {
        return Ok(Checked::Values(vec![count]));
    }
    let everything = grounds.scope.logs()?.everything()?;
    let any = garimpo.reader.log_lines(grounds.place(window), &everything, 1).await?;
    Ok(if any.is_empty() { Checked::Silent } else { Checked::Quiet })
}

pub async fn check_use_of_logs(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    pipeline: &str,
    window: Window,
) -> Result<Outcome<Checked>, database::Error> {
    let feed = crate::observability::FeedChoice::Default;
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, SignalKind::Logs, feed).await?);
    let scoped = or_refuse!(grounds.scope.logs().and_then(|scope| scope.scope(pipeline)));
    let per_hour = sentinel::check::USE_LINES_PER_HOUR_MAX;
    let (mut lines, mut end) = (0, window.end);
    while end > window.start {
        let start = (end - time::Duration::HOUR).max(window.start);
        let place = grounds.place(Window { start, end });
        let found = or_refuse!(garimpo.reader.log_lines(place, &scoped, per_hour.into()).await);
        lines += found.len().min(per_hour.into());
        end = start;
    }
    Ok(Outcome::Read(or_refuse!(counted_lines(garimpo, &grounds, window, count_of(lines)).await)))
}

pub async fn is_zero_measured(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    feed: database::types::Uuidv7,
    kind: SignalKind,
    window: Window,
) -> Result<Outcome<bool>, database::Error> {
    let choice = crate::observability::FeedChoice::PublicId(feed);
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, kind, choice).await?);
    let place = grounds.place(window);
    Ok(Outcome::Read(match kind {
        SignalKind::Metrics => true,
        SignalKind::Logs => {
            let everything = or_refuse!(grounds.scope.logs().and_then(|scope| scope.everything()));
            !or_refuse!(garimpo.reader.log_lines(place, &everything, 1).await).is_empty()
        },
        SignalKind::Traces => {
            let everything = or_refuse!(grounds.scope.traces().and_then(|scope| scope.scope("")));
            or_refuse!(garimpo.reader.spans(place, &everything, 1, 1).await).traces > 0
        },
    }))
}

impl SignalKind {
    #[must_use]
    pub const fn of(kind: database::types::observability::ProjectProbeKind) -> Self {
        match kind {
            database::types::observability::ProjectProbeKind::Metrics => Self::Metrics,
            database::types::observability::ProjectProbeKind::Logs => Self::Logs,
            database::types::observability::ProjectProbeKind::Traces => Self::Traces,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    pub kind: SignalKind,
    pub feed: crate::observability::FeedChoice,
    pub query: database::types::mcp::SignalQueryText,
    pub threshold: Option<database::types::observability::ProbeThreshold>,
    pub window_seconds: database::types::observability::ObservabilityWindowSeconds,
}

impl Trial {
    fn fires(&self, value: f64) -> bool {
        let (comparison, threshold) = match self.threshold {
            Some(threshold) => (
                crate::sentinel::observability::map_comparison(threshold.comparator()),
                threshold.value(),
            ),
            None => (sentinel::config::Comparison::Above, 0.0),
        };
        comparison.breaches(value, threshold)
    }

    const fn worse(&self, one: f64, other: f64) -> f64 {
        let low_is_bad = match self.threshold {
            None => false,
            Some(threshold) => matches!(
                threshold.comparator(),
                database::types::observability::ProbeThresholdComparator::Lt
                    | database::types::observability::ProbeThresholdComparator::Lte
            ),
        };
        if low_is_bad { one.min(other) } else { one.max(other) }
    }

    fn window_seconds(&self) -> u32 {
        u32::try_from(self.window_seconds.get())
            .unwrap_or_else(|_| unreachable!("a probe's window is 60..=86400 seconds"))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tried {
    pub feed_id: database::types::DataSourceFeedId,
    pub scoped_query: String,
    pub points_evaluated: u32,
    pub points_fired: u32,
    pub points: Vec<(i64, f64)>,
}

impl Tried {
    #[must_use]
    pub const fn has_data(&self) -> bool {
        self.points_evaluated > 0
    }

    #[must_use]
    pub const fn fires_on_most(&self) -> bool {
        self.points_fired > self.points_evaluated / 2
    }
}

fn worst_points(found: &[sentinel::sources::Series], trial: &Trial) -> Vec<(i64, f64)> {
    let mut points = std::collections::BTreeMap::new();
    for (at, value) in found.iter().flat_map(|series| &series.points) {
        let worst = points.entry(*at).or_insert(*value);
        *worst = trial.worse(*worst, *value);
    }
    points.into_iter().collect()
}

fn tally(points: &[(i64, f64)], trial: &Trial) -> (u32, u32) {
    points.iter().fold((0, 0), |(evaluated, fired), (_, value)| {
        (evaluated + 1, fired + u32::from(trial.fires(*value)))
    })
}

pub async fn backtest(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    trial: &Trial,
    now: time::OffsetDateTime,
) -> Result<Outcome<Tried>, database::Error> {
    let window = Window::ending(Some(now), Some(BACKTEST_SECONDS), now)
        .unwrap_or_else(|error| unreachable!("the last seven days: {error}"));
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, trial.kind, trial.feed).await?);
    let place = grounds.place(window);
    let scoped = or_refuse!(grounds.scope.probe(trial.kind, &trial.query));
    let points = match &scoped {
        ScopedQuery::Metrics(scoped) => {
            let reading = garimpo.reader.metrics(place, scoped, BACKTEST_STEP, BACKTEST_SERIES_MAX);
            worst_points(&or_refuse!(reading.await), trial)
        },
        ScopedQuery::Logs(scoped) => {
            let everything = or_refuse!(grounds.scope.logs().and_then(|scope| scope.everything()));
            let any = or_refuse!(garimpo.reader.log_lines(place, &everything, 1).await);
            if any.is_empty() {
                Vec::new()
            } else {
                let counted = std::time::Duration::from_secs(trial.window_seconds().into());
                let reading = garimpo.reader.log_counts(place, scoped, counted, BACKTEST_STEP);
                on_grid(&or_refuse!(reading.await), window, BACKTEST_STEP)
            }
        },
        ScopedQuery::Traces(scoped) => {
            let everything = or_refuse!(grounds.scope.traces().and_then(|scope| scope.scope("")));
            let any = or_refuse!(garimpo.reader.spans(place, &everything, 1, 1).await);
            let mut points = Vec::new();
            if any.traces > 0 {
                let seconds = time::Duration::seconds(trial.window_seconds().into());
                let apart =
                    time::Duration::seconds(i64::from(BACKTEST_SECONDS / BACKTEST_TRACE_SAMPLES));
                let mut end = window.end;
                for _ in 0..BACKTEST_TRACE_SAMPLES {
                    let place = grounds.place(Window { start: end - seconds, end });
                    let limit = u32::from(TRACES_SAMPLED_MAX);
                    let found = or_refuse!(garimpo.reader.spans(place, scoped, limit, 1).await);
                    points.push((end.unix_timestamp(), count_of(found.traces)));
                    end -= apart;
                }
            }
            points.reverse();
            points
        },
    };
    let (points_evaluated, points_fired) = tally(&points, trial);
    assert!(points_fired <= points_evaluated);
    Ok(Outcome::Read(Tried {
        feed_id: grounds.feed.feed.id,
        scoped_query: scoped.as_str().to_owned(),
        points_evaluated,
        points_fired,
        points: points.into_iter().filter(|(_, value)| value.is_finite()).collect(),
    }))
}
