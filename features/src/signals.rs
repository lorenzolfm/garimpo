pub(crate) const WINDOW_SECONDS_MIN: u32 = 60;
pub(crate) const WINDOW_SECONDS_MAX: u32 = 7 * 24 * 3_600;
const SERIES_MAX: u16 = 50;
const REASON_BYTES_MAX: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    start: time::OffsetDateTime,
    end: time::OffsetDateTime,
}

impl Window {
    pub(crate) fn ending(end: time::OffsetDateTime, seconds: u32) -> Self {
        assert!((WINDOW_SECONDS_MIN..=WINDOW_SECONDS_MAX).contains(&seconds));
        let end = end.to_offset(time::UtcOffset::UTC);
        let end = end - time::Duration::nanoseconds(i64::from(end.nanosecond()));
        let start = end - time::Duration::seconds(i64::from(seconds));
        assert!(start < end);
        Self { start, end }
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
}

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

pub trait SignalReader: Send + Sync + 'static {
    fn metrics<'a>(
        &'a self,
        place: Place<'a>,
        scoped: &'a sentinel::scope::ScopedPromql,
        step: std::num::NonZeroU32,
        limit: u32,
    ) -> Reading<'a, Vec<sentinel::sources::Series>>;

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SignalKind {
    Metrics,
    Logs,
}

impl SignalKind {
    const fn feed_type(self) -> database::types::data_sources::DataSourceFeedType {
        match self {
            Self::Metrics => database::types::data_sources::DataSourceFeedType::Prometheus,
            Self::Logs => database::types::data_sources::DataSourceFeedType::Loki,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    NoMapping,
    MappingDisabled,
    NoMappedService,
    Feed(crate::observability::UnusableFeed),
    TokenUnreadable,
    Query(sentinel::scope::Refused),
    DataSource(crate::data_sources::Failure),
    Rejected(String),
    TooLarge,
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
pub(crate) enum Outcome<T> {
    Read(T),
    Refused(Refusal),
}

#[derive(Clone, Copy)]
pub struct Garimpo<'a> {
    pub pool: &'a database::Pool,
    pub cipher: &'a seal::Cipher,
    pub reader: &'a dyn SignalReader,
}

struct ProjectScope {
    project_slug: database::types::ProjectSlug,
    mapping: database::queries::observability::ProjectObservabilityRow,
    services: Vec<database::types::observability::ObservabilityServiceName>,
}

impl ProjectScope {
    async fn of(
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
    ) -> Result<Result<Self, Refusal>, database::Error> {
        let found = garimpo
            .pool
            .read(async move |connection| {
                let scope = match ProjectScope::of(connection, project_id).await? {
                    Ok(scope) => scope,
                    Err(refusal) => return Ok(Err(refusal)),
                };
                let feed =
                    match crate::observability::only_feed(connection, kind.feed_type()).await? {
                        Ok(feed) => feed,
                        Err(refusal) => return Ok(Err(Refusal::Feed(refusal))),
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
}

fn clipped(text: &str, bytes_max: usize) -> String {
    text[..text.floor_char_boundary(bytes_max)].to_owned()
}

macro_rules! or_refuse {
    ($result:expr) => {
        match $result {
            Ok(value) => value,
            Err(refusal) => return Ok(Outcome::Refused(refusal.into())),
        }
    };
}

fn count_of(items: usize) -> f64 {
    u32::try_from(items).map_or(f64::INFINITY, f64::from)
}

const ONE_POINT: std::num::NonZeroU32 = std::num::NonZeroU32::new(60).unwrap();

fn latest_values(found: &[sentinel::sources::Series]) -> Vec<f64> {
    let latest = |series: &sentinel::sources::Series| {
        series.points.iter().rev().map(|(_, value)| *value).find(|value| value.is_finite())
    };
    found.iter().filter_map(latest).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Checked {
    Values(Vec<f64>),
    Quiet,
    Silent,
}

pub(crate) async fn check_metrics(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    query: &str,
    window: Window,
) -> Result<Outcome<Checked>, database::Error> {
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, SignalKind::Metrics).await?);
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

pub(crate) async fn check_logs(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    pipeline: &str,
    window: Window,
) -> Result<Outcome<Checked>, database::Error> {
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, SignalKind::Logs).await?);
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

pub(crate) async fn check_use_of_logs(
    garimpo: Garimpo<'_>,
    project_id: database::types::ProjectId,
    pipeline: &str,
    window: Window,
) -> Result<Outcome<Checked>, database::Error> {
    let grounds = or_refuse!(Grounds::of(garimpo, project_id, SignalKind::Logs).await?);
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
