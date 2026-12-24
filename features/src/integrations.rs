pub const DAY: time::Duration = time::Duration::DAY;
pub const SAMPLE_LINES_MAX: usize = 10;

const _: () = assert!(
    integrations::config::SQL_BYTES_MAX
        <= database::types::integrations::INTEGRATION_REQUEST_BYTES_MAX
);
const _: () =
    assert!(integrations::config::WINDOW_MINUTES_MAX * 60 <= crate::signals::WINDOW_SECONDS_MAX);
const _: () = assert!(integrations::config::LOG_LINES_COUNTED_MAX == crate::signals::LINES_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    Refused(String),
    Failed(String),
}

impl std::fmt::Display for Unread {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(reason) => write!(formatter, "refused: {reason}"),
            Self::Failed(reason) => write!(formatter, "failed: {reason}"),
        }
    }
}

impl std::error::Error for Unread {}

pub type Reading<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T, Unread>> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatabaseAsk<'a> {
    pub sql: &'a str,
    pub shown: &'a [String],
}

#[derive(Debug, Clone, PartialEq)]
pub struct DatabaseAnswer {
    pub rows: integrations::answer::Rows,
    pub cost: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub owner: database::types::GithubLogin,
    pub name: database::types::GithubRepoName,
    pub installation_id: Option<database::types::PositiveBigint>,
    pub default_branch: database::types::NonEmptyText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemState {
    Open,
    Closed,
    All,
}

impl ItemState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::All => "all",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GithubList {
    Issues(ItemState),
    PullRequests(ItemState),
    Discussions,
    Releases,
}

impl GithubList {
    #[must_use]
    pub const fn needs(self) -> integrations::config::GithubRead {
        match self {
            Self::Issues(_) => integrations::config::GithubRead::Issues,
            Self::PullRequests(_) => integrations::config::GithubRead::PullRequests,
            Self::Discussions => integrations::config::GithubRead::Discussions,
            Self::Releases => integrations::config::GithubRead::Releases,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GithubThread {
    Issue,
    PullRequest,
    Discussion,
}

impl GithubThread {
    #[must_use]
    pub const fn needs(self) -> integrations::config::GithubRead {
        match self {
            Self::Issue => integrations::config::GithubRead::Issues,
            Self::PullRequest => integrations::config::GithubRead::PullRequests,
            Self::Discussion => integrations::config::GithubRead::Discussions,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GithubAsk {
    List { list: GithubList, limit: std::num::NonZeroU8 },
    One { thread: GithubThread, number: std::num::NonZeroU32 },
    File { path: String },
}

impl GithubAsk {
    const fn needs(&self) -> integrations::config::GithubRead {
        match self {
            Self::List { list, .. } => list.needs(),
            Self::One { thread, .. } => thread.needs(),
            Self::File { .. } => integrations::config::GithubRead::Files,
        }
    }

    fn request(&self) -> String {
        let what = self.needs().label();
        match self {
            Self::List { list, limit } => match list {
                GithubList::Issues(state) | GithubList::PullRequests(state) => {
                    format!("{what} {} limit {limit}", state.as_str())
                },
                GithubList::Discussions | GithubList::Releases => format!("{what} limit {limit}"),
            },
            Self::One { number, .. } => format!("{what} {number}"),
            Self::File { path } => format!("{what} {path}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GithubAnswer {
    List(integrations::github::Listed),
    One { item: Box<integrations::github::Item>, comments: Vec<integrations::github::Comment> },
    File { path: String, text: String },
}

impl GithubAnswer {
    fn size(&self) -> (usize, usize) {
        let item = |item: &integrations::github::Item| item.title.len() + item.body.len();
        match self {
            Self::List(listed) => (listed.items.len(), listed.items.iter().map(item).sum()),
            Self::One { item: one, comments } => {
                let said: usize = comments.iter().map(|comment| comment.body.len()).sum();
                (1 + comments.len(), item(one) + said)
            },
            Self::File { text, .. } => (1, text.len()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageAnswer {
    pub url: String,
    pub status: u16,
    pub location: Option<String>,
    pub headers: std::collections::BTreeMap<String, String>,
    pub elapsed_ms: u32,
    pub body_bytes: usize,
    pub page: Option<integrations::page::Page>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Mobile,
    Desktop,
}

impl Device {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mobile => "mobile",
            Self::Desktop => "desktop",
        }
    }
}

pub trait Reader: Send + Sync + 'static {
    fn database<'a>(
        &'a self,
        postgres: &'a integrations::config::Postgres,
        ask: DatabaseAsk<'a>,
    ) -> Reading<'a, DatabaseAnswer>;

    fn github<'a>(
        &'a self,
        repository: &'a Repository,
        ask: &'a GithubAsk,
    ) -> Reading<'a, GithubAnswer>;

    fn page<'a>(
        &'a self,
        site: &'a integrations::config::Site,
        path: &'a str,
    ) -> Reading<'a, PageAnswer>;

    fn audit<'a>(
        &'a self,
        site: &'a integrations::config::Site,
        audit: &'a integrations::config::Audit,
        path: &'a str,
        device: Device,
    ) -> Reading<'a, integrations::audit::Report>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateProject(String);

impl std::fmt::Display for DuplicateProject {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "two files configure the project {:?}", self.0)
    }
}

impl std::error::Error for DuplicateProject {}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Configs(std::collections::BTreeMap<String, integrations::config::Config>);

impl Configs {
    pub fn new(
        all: impl IntoIterator<Item = integrations::config::Config>,
    ) -> Result<Self, DuplicateProject> {
        let mut configs = std::collections::BTreeMap::new();
        for config in all {
            let project = config.project().to_owned();
            if configs.insert(project.clone(), config).is_some() {
                return Err(DuplicateProject(project));
            }
        }
        Ok(Self(configs))
    }

    #[must_use]
    pub fn of(&self, project: &str) -> Option<&integrations::config::Config> {
        self.0.get(project)
    }

    pub fn iter(&self) -> impl Iterator<Item = &integrations::config::Config> {
        self.0.values()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    NotConfigured(&'static str),
    NoSavedQuery(String),
    NotAllowed(String),
    Invalid(String),
    Spent { kind: database::types::integrations::IntegrationKind, per_day: u32 },
    Unread(Unread),
    Signal(crate::signals::Refusal),
    Value(integrations::answer::NoValueColumn),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured(what) => {
                write!(formatter, "this project has no {what}: see list_integrations")
            },
            Self::NoSavedQuery(name) => {
                write!(formatter, "no saved query is named {name:?}: see list_integrations")
            },
            Self::NotAllowed(what) => {
                write!(formatter, "this project's configuration doesn't allow {what}")
            },
            Self::Invalid(reason) => formatter.write_str(reason),
            Self::Spent { kind, per_day } => write!(
                formatter,
                "the project's {} budget of {per_day} reads in 24 hours is spent",
                kind.label()
            ),
            Self::Unread(unread) => write!(formatter, "{unread}"),
            Self::Signal(refusal) => write!(formatter, "{refusal}"),
            Self::Value(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for Refusal {}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome<T> {
    Read(T),
    Refused(Refusal),
}

#[derive(Clone, Copy)]
pub struct Integrations<'a> {
    pub pool: &'a database::Pool,
    pub configs: &'a Configs,
    pub reader: &'a dyn Reader,
}

#[derive(Clone)]
pub struct Source {
    pub configs: std::sync::Arc<Configs>,
    pub reader: std::sync::Arc<dyn Reader>,
}

impl Source {
    #[must_use]
    pub fn on<'a>(&'a self, pool: &'a database::Pool) -> Integrations<'a> {
        Integrations { pool, configs: &self.configs, reader: self.reader.as_ref() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered<T> {
    pub result_id: database::types::Uuidv7,
    pub answer: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asker {
    pub who: database::queries::integration_reads::Asker,
    pub project_id: database::types::ProjectId,
}

impl From<crate::signals::Asker> for Asker {
    fn from(asker: crate::signals::Asker) -> Self {
        let crate::signals::Asker { token_id, project_id } = asker;
        Self { who: database::queries::integration_reads::Asker::Token(token_id), project_id }
    }
}

struct Size {
    items: usize,
    bytes: usize,
    cost: Option<f64>,
}

struct Request<'a> {
    kind: database::types::integrations::IntegrationKind,
    saved_query: Option<&'a sentinel::config::ProbeName>,
    text: String,
    per_day: Option<u32>,
}

macro_rules! or_refuse {
    ($result:expr) => {
        match $result {
            Ok(value) => value,
            Err(refusal) => return Ok(Outcome::Refused(refusal)),
        }
    };
}

fn stored(count: usize) -> database::types::NonNegativeInteger {
    i32::try_from(count)
        .unwrap_or(i32::MAX)
        .try_into()
        .unwrap_or_else(|_| unreachable!("a count isn't negative"))
}

impl<'a> Integrations<'a> {
    async fn project(
        self,
        project_id: database::types::ProjectId,
    ) -> Result<
        (database::queries::ci_projects::Project, Option<&'a integrations::config::Config>),
        database::Error,
    > {
        let project = self
            .pool
            .read(async move |connection| {
                database::queries::ci_projects::find_project_by_id(connection, project_id).await
            })
            .await?
            .unwrap_or_else(|| unreachable!("a token's project is a row of projects"));
        let config = self.configs.of(project.slug.as_str());
        Ok((project, config))
    }

    async fn admitted(
        self,
        asker: crate::integrations::Asker,
        request: Request<'_>,
    ) -> Result<Result<database::queries::integration_reads::Admitted, Refusal>, database::Error>
    {
        let Request { kind, saved_query, text, per_day } = request;
        let text = match database::types::integrations::IntegrationRequest::try_from(text) {
            Ok(text) => text,
            Err(error) => return Ok(Err(Refusal::Invalid(format!("the request {error}")))),
        };
        let saved_query = saved_query.map(|name| {
            name.as_str()
                .parse()
                .unwrap_or_else(|_| unreachable!("a probe's name is the same in both crates"))
        });
        let read = database::queries::integration_reads::NewRead {
            asker: asker.who,
            project_id: asker.project_id,
            kind,
            saved_query,
            request: text,
        };
        self.pool
            .write(async move |connection| {
                if let Some(per_day) = per_day {
                    let since = connection.now().get() - DAY;
                    let used = database::queries::integration_reads::count_since(
                        connection,
                        read.project_id,
                        read.kind,
                        since,
                    )
                    .await?;
                    if used >= per_day {
                        return Ok(Err(Refusal::Spent { kind: read.kind, per_day }));
                    }
                }
                database::queries::integration_reads::record(connection, &read).await.map(Ok)
            })
            .await
    }

    async fn logged<T: Send>(
        self,
        asker: crate::integrations::Asker,
        request: Request<'_>,
        reading: Reading<'_, T>,
        size: impl Fn(&T) -> Size,
    ) -> Result<Outcome<Answered<T>>, database::Error> {
        let kind = request.kind.label();
        let admitted = or_refuse!(self.admitted(asker, request).await?);
        let began = tokio::time::Instant::now();
        let found = reading.await;
        let elapsed_ms = i32::try_from(began.elapsed().as_millis()).unwrap_or(i32::MAX);
        let (outcome, Size { items, bytes, cost }) = match &found {
            Ok(answer) => {
                (database::types::integrations::IntegrationReadOutcome::Answered, size(answer))
            },
            Err(unread) => {
                let outcome = match unread {
                    Unread::Refused(_) => {
                        database::types::integrations::IntegrationReadOutcome::Refused
                    },
                    Unread::Failed(_) => {
                        database::types::integrations::IntegrationReadOutcome::Failed
                    },
                };
                (outcome, Size { items: 0, bytes: 0, cost: None })
            },
        };
        tracing::info!(
            result_id = %*admitted.public_id,
            project_id = *asker.project_id,
            asker = ?asker.who,
            kind,
            outcome = outcome.label(),
            items,
            bytes,
            elapsed_ms,
            "integration read"
        );
        let finished = database::queries::integration_reads::Finished {
            outcome,
            items: stored(items),
            bytes: stored(bytes),
            elapsed_ms: elapsed_ms
                .try_into()
                .unwrap_or_else(|_| unreachable!("a wait isn't negative")),
            cost: cost.filter(|cost| cost.is_finite() && *cost >= 0.0),
        };
        self.pool
            .write(async move |connection| {
                database::queries::integration_reads::finish(connection, admitted.id, &finished)
                    .await
            })
            .await?;
        Ok(match found {
            Ok(answer) => Outcome::Read(Answered { result_id: admitted.public_id, answer }),
            Err(unread) => Outcome::Refused(Refusal::Unread(unread)),
        })
    }

    async fn sql(
        self,
        asker: crate::integrations::Asker,
        postgres: &integrations::config::Postgres,
        saved_query: Option<&sentinel::config::ProbeName>,
        ask: DatabaseAsk<'_>,
        budgeted: bool,
    ) -> Result<Outcome<Answered<DatabaseAnswer>>, database::Error> {
        let request = Request {
            kind: database::types::integrations::IntegrationKind::Postgres,
            saved_query,
            text: ask.sql.to_owned(),
            per_day: budgeted.then_some(postgres.budget().reads_per_day),
        };
        let reading = self.reader.database(postgres, ask);
        self.logged(asker, request, reading, |answer| Size {
            items: answer.rows.rows.len(),
            bytes: answer.rows.bytes,
            cost: Some(answer.cost),
        })
        .await
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Used {
    pub kind: database::types::integrations::IntegrationKind,
    pub used: u32,
    pub per_day: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Described<'a> {
    pub project: database::types::ProjectSlug,
    pub config: Option<&'a integrations::config::Config>,
    pub budgets: Vec<Used>,
}

fn budgets(
    config: &integrations::config::Config,
) -> Vec<(database::types::integrations::IntegrationKind, u32)> {
    let mut budgets = Vec::new();
    if let Some(postgres) = config.postgres() {
        budgets.push((
            database::types::integrations::IntegrationKind::Postgres,
            postgres.budget().reads_per_day,
        ));
    }
    if let Some(github) = config.github() {
        let kind = database::types::integrations::IntegrationKind::Github;
        budgets.push((kind, github.reads_per_day()));
    }
    if let Some(site) = config.site() {
        let kind = database::types::integrations::IntegrationKind::Site;
        budgets.push((kind, site.reads_per_day()));
        if let Some(audit) = site.audit() {
            let kind = database::types::integrations::IntegrationKind::SiteAudit;
            budgets.push((kind, audit.audits_per_day()));
        }
    }
    budgets
}

pub async fn describe(
    integrations: Integrations<'_>,
    project_id: database::types::ProjectId,
) -> Result<Described<'_>, database::Error> {
    let (project, config) = integrations.project(project_id).await?;
    let wanted = config.map_or_default(budgets);
    let budgets = integrations
        .pool
        .read(async move |connection| {
            let since = connection.now().get() - DAY;
            let mut budgets = Vec::with_capacity(wanted.len());
            for (kind, per_day) in &wanted {
                let used = database::queries::integration_reads::count_since(
                    connection, project_id, *kind, since,
                )
                .await?;
                budgets.push(Used { kind: *kind, used, per_day: *per_day });
            }
            Ok(budgets)
        })
        .await?;
    Ok(Described { project: project.slug, config, budgets })
}

pub async fn query_database(
    integrations: Integrations<'_>,
    asker: crate::signals::Asker,
    sql: &str,
) -> Result<Outcome<Answered<DatabaseAnswer>>, database::Error> {
    let (_, config) = integrations.project(asker.project_id).await?;
    let postgres = or_refuse!(
        config
            .and_then(integrations::config::Config::postgres)
            .ok_or(Refusal::NotConfigured("database"))
    );
    let ask = DatabaseAsk { sql, shown: &[] };
    integrations.sql(asker.into(), postgres, None, ask, true).await
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ran {
    Rows {
        answered: Answered<DatabaseAnswer>,
        breaching: Vec<usize>,
    },
    Series {
        answered: crate::signals::Answered<crate::signals::MetricSeries>,
        latest: Vec<Option<f64>>,
        breaching: Vec<usize>,
    },
    Lines {
        answered: crate::signals::Answered<crate::signals::LogLine>,
        count: u16,
        fires: bool,
    },
}

impl Ran {
    #[must_use]
    pub const fn fires(&self) -> bool {
        match self {
            Self::Rows { breaching, .. } | Self::Series { breaching, .. } => !breaching.is_empty(),
            Self::Lines { fires, .. } => *fires,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedRun {
    pub query: integrations::config::SavedQuery,
    pub ran: Ran,
}

fn nonzero(value: u16) -> std::num::NonZeroU16 {
    std::num::NonZeroU16::new(value).unwrap_or_else(|| unreachable!("a limit isn't zero"))
}

fn latest(series: &crate::signals::MetricSeries) -> Option<f64> {
    let values = series.points.iter().rev().filter_map(|(_, value)| value.parse::<f64>().ok());
    values.into_iter().find(|value| value.is_finite())
}

fn signal_request(
    query: &str,
    window_minutes: u32,
    limit: u16,
    now: time::OffsetDateTime,
) -> crate::signals::QueryRequest {
    let seconds = window_minutes.saturating_mul(60);
    crate::signals::QueryRequest {
        feed: crate::observability::FeedChoice::Default,
        window: crate::signals::Window::ending(None, Some(seconds), now)
            .unwrap_or_else(|error| unreachable!("a saved query's window is valid: {error}")),
        query: query
            .to_owned()
            .try_into()
            .unwrap_or_else(|error| unreachable!("a saved query's text is valid: {error}")),
        limit: nonzero(limit),
    }
}

pub async fn run_saved_query(
    integrations: Integrations<'_>,
    signals: Option<crate::signals::Garimpo<'_>>,
    asker: crate::signals::Asker,
    name: &str,
) -> Result<Outcome<SavedRun>, database::Error> {
    let (_, config) = integrations.project(asker.project_id).await?;
    let config = or_refuse!(config.ok_or(Refusal::NotConfigured("integration")));
    let query =
        or_refuse!(config.query(name).ok_or_else(|| Refusal::NoSavedQuery(name.to_owned())));
    let no_grafana = Refusal::NotConfigured("Grafana");
    let now = integrations.pool.now().get();
    let ran = match query.ask() {
        integrations::config::Ask::Sql { sql, value, shown } => {
            let postgres =
                config.postgres().unwrap_or_else(|| unreachable!("parse gives SQL a database"));
            let ask = DatabaseAsk { sql, shown };
            let answered =
                integrations.sql(asker.into(), postgres, Some(query.name()), ask, true).await?;
            let answered = match answered {
                Outcome::Read(answered) => answered,
                Outcome::Refused(refusal) => return Ok(Outcome::Refused(refusal)),
            };
            let rows = &answered.answer.rows;
            let breaching = integrations::answer::breaching_rows(rows, value, query.threshold());
            Ran::Rows { breaching: or_refuse!(breaching.map_err(Refusal::Value)), answered }
        },
        integrations::config::Ask::Promql { query: promql, window_minutes } => {
            let signals = or_refuse!(signals.ok_or(no_grafana));
            let limit = crate::signals::SERIES_MAX;
            let request = signal_request(promql, *window_minutes, limit, now);
            let step = request
                .window
                .step(None)
                .unwrap_or_else(|error| unreachable!("the default step is valid: {error}"));
            let answered = crate::signals::query_metrics(signals, asker, request, step).await?;
            let answered = match answered {
                crate::signals::Outcome::Read(answered) => answered,
                crate::signals::Outcome::Refused(refusal) => {
                    return Ok(Outcome::Refused(Refusal::Signal(refusal)));
                },
            };
            let latest: Vec<Option<f64>> = answered.page.items.iter().map(latest).collect();
            let breaching =
                integrations::answer::breaching_series(latest.iter().copied(), query.threshold());
            Ran::Series { answered, latest, breaching }
        },
        integrations::config::Ask::Logql { pipeline, window_minutes } => {
            let signals = or_refuse!(signals.ok_or(no_grafana));
            let limit = crate::signals::LINES_MAX;
            let request = signal_request(pipeline, *window_minutes, limit, now);
            let answered = match crate::signals::query_logs(signals, asker, request).await? {
                crate::signals::Outcome::Read(answered) => answered,
                crate::signals::Outcome::Refused(refusal) => {
                    return Ok(Outcome::Refused(Refusal::Signal(refusal)));
                },
            };
            let count = u16::try_from(answered.page.found).unwrap_or(limit).min(limit);
            let fires = integrations::answer::breaching_lines(count, query.threshold());
            Ran::Lines { answered, count, fires }
        },
    };
    Ok(Outcome::Read(SavedRun { query: query.clone(), ran }))
}

pub async fn read_github(
    integrations: Integrations<'_>,
    asker: crate::signals::Asker,
    ask: &GithubAsk,
) -> Result<Outcome<Answered<GithubAnswer>>, database::Error> {
    let (project, config) = integrations.project(asker.project_id).await?;
    let github = or_refuse!(
        config
            .and_then(integrations::config::Config::github)
            .ok_or(Refusal::NotConfigured("GitHub integration"))
    );
    let allowed = match ask {
        GithubAsk::File { path } => github.allows_file(path),
        GithubAsk::List { .. } | GithubAsk::One { .. } => github.may_read(ask.needs()),
    };
    if !allowed {
        return Ok(Outcome::Refused(Refusal::NotAllowed(ask.request())));
    }
    let repository = Repository {
        owner: project.github_owner,
        name: project.github_repo,
        installation_id: project.installation_id,
        default_branch: project.default_branch,
    };
    let request = Request {
        kind: database::types::integrations::IntegrationKind::Github,
        saved_query: None,
        text: ask.request(),
        per_day: Some(github.reads_per_day()),
    };
    let reading = integrations.reader.github(&repository, ask);
    integrations
        .logged(asker.into(), request, reading, |answer| {
            let (items, bytes) = answer.size();
            Size { items, bytes, cost: None }
        })
        .await
}

fn site_of<'a>(
    config: Option<&'a integrations::config::Config>,
    path: &str,
) -> Result<&'a integrations::config::Site, Refusal> {
    let site = config
        .and_then(integrations::config::Config::site)
        .ok_or(Refusal::NotConfigured("website"))?;
    if !site.allows(path) {
        return Err(Refusal::NotAllowed(format!("the path {path:?}")));
    }
    Ok(site)
}

pub async fn read_page(
    integrations: Integrations<'_>,
    asker: crate::signals::Asker,
    path: &str,
) -> Result<Outcome<Answered<PageAnswer>>, database::Error> {
    let (_, config) = integrations.project(asker.project_id).await?;
    let site = or_refuse!(site_of(config, path));
    let request = Request {
        kind: database::types::integrations::IntegrationKind::Site,
        saved_query: None,
        text: path.to_owned(),
        per_day: Some(site.reads_per_day()),
    };
    let reading = integrations.reader.page(site, path);
    integrations
        .logged(asker.into(), request, reading, |answer| Size {
            items: 1,
            bytes: answer.body_bytes,
            cost: None,
        })
        .await
}

pub async fn audit_page(
    integrations: Integrations<'_>,
    asker: crate::signals::Asker,
    path: &str,
    device: Device,
) -> Result<Outcome<Answered<integrations::audit::Report>>, database::Error> {
    let (_, config) = integrations.project(asker.project_id).await?;
    let site = or_refuse!(site_of(config, path));
    let audit = or_refuse!(site.audit().ok_or(Refusal::NotConfigured("website audit")));
    let request = Request {
        kind: database::types::integrations::IntegrationKind::SiteAudit,
        saved_query: None,
        text: format!("{} {path}", device.as_str()),
        per_day: Some(audit.audits_per_day()),
    };
    let reading = integrations.reader.audit(site, audit, path, device);
    integrations
        .logged(asker.into(), request, reading, |report| Size {
            items: report.failed_total,
            bytes: report.screenshot.as_ref().map_or(0, String::len),
            cost: None,
        })
        .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckSql<'a> {
    Saved(&'a str),
    Written(&'a str),
}

fn number_or_rows(rows: &integrations::answer::Rows) -> Option<f64> {
    let [row] = rows.rows.as_slice() else { return Some(count(rows.rows.len())) };
    let [cell] = row.as_slice() else { return Some(count(rows.rows.len())) };
    cell.as_ref()?.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn count(rows: usize) -> f64 {
    f64::from(u32::try_from(rows).unwrap_or(u32::MAX))
}

pub async fn check_database(
    integrations: Integrations<'_>,
    asker: crate::integrations::Asker,
    check: CheckSql<'_>,
) -> Result<Outcome<f64>, database::Error> {
    let (_, config) = integrations.project(asker.project_id).await?;
    let config = or_refuse!(config.ok_or(Refusal::NotConfigured("database")));
    let postgres = or_refuse!(config.postgres().ok_or(Refusal::NotConfigured("database")));
    match check {
        CheckSql::Written(sql) => {
            let ask = DatabaseAsk { sql, shown: &[] };
            let answered = match integrations.sql(asker, postgres, None, ask, true).await? {
                Outcome::Read(answered) => answered,
                Outcome::Refused(refusal) => return Ok(Outcome::Refused(refusal)),
            };
            let no_number = || Refusal::Invalid("the query gave no number".to_owned());
            let number = number_or_rows(&answered.answer.rows).ok_or_else(no_number);
            Ok(Outcome::Read(or_refuse!(number)))
        },
        CheckSql::Saved(name) => {
            let saved = or_refuse!(
                config.query(name).ok_or_else(|| { Refusal::NoSavedQuery(name.to_owned()) })
            );
            let integrations::config::Ask::Sql { sql, value, shown } = saved.ask() else {
                return Ok(Outcome::Refused(Refusal::NoSavedQuery(name.to_owned())));
            };
            let ask = DatabaseAsk { sql, shown };
            let answered =
                match integrations.sql(asker, postgres, Some(saved.name()), ask, true).await? {
                    Outcome::Read(answered) => answered,
                    Outcome::Refused(refusal) => return Ok(Outcome::Refused(refusal)),
                };
            let rows = &answered.answer.rows;
            let breaching = integrations::answer::breaching_rows(rows, value, saved.threshold());
            Ok(Outcome::Read(count(or_refuse!(breaching.map_err(Refusal::Value)).len())))
        },
    }
}

fn closest(rows: &integrations::answer::Rows, column: &str, cited: f64) -> Option<f64> {
    let at = rows.columns.iter().position(|name| name == column)?;
    rows.rows
        .iter()
        .filter_map(|row| row[at].as_ref()?.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .min_by(|left, right| (left - cited).abs().total_cmp(&(right - cited).abs()))
}

pub async fn measure_again(
    integrations: Integrations<'_>,
    asker: crate::signals::Asker,
    result: &database::queries::integration_reads::Recorded,
    column: Option<&str>,
    cited: f64,
) -> Result<Outcome<Option<f64>>, database::Error> {
    if result.kind != database::types::integrations::IntegrationKind::Postgres {
        return Ok(Outcome::Read(None));
    }
    let (_, config) = integrations.project(asker.project_id).await?;
    let config = or_refuse!(config.ok_or(Refusal::NotConfigured("integration")));
    let postgres = or_refuse!(config.postgres().ok_or(Refusal::NotConfigured("database")));
    let sql = result.request.as_str();
    let saved = result.saved_query.as_ref().and_then(|name| config.query(name.as_str()));
    let (name, shown) = match saved.map(|saved| (saved.name(), saved.ask())) {
        Some((name, integrations::config::Ask::Sql { sql: current, shown, .. }))
            if current == sql =>
        {
            (Some(name), shown.as_slice())
        },
        _ => (None, [].as_slice()),
    };
    let ask = DatabaseAsk { sql, shown };
    let answered = match integrations.sql(asker.into(), postgres, name, ask, false).await? {
        Outcome::Read(answered) => answered,
        Outcome::Refused(refusal) => return Ok(Outcome::Refused(refusal)),
    };
    let rows = &answered.answer.rows;
    Ok(Outcome::Read(match column {
        None => u32::try_from(rows.rows.len()).ok().map(f64::from),
        Some(column) => closest(rows, column, cited),
    }))
}
