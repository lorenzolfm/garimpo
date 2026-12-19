pub const TOKEN_BYTES_MAX: usize = 1024;
pub const SUGGESTION_FEEDS_MAX: usize = 3;
pub const SUGGESTED_NAMESPACES_MAX: usize = 8;

const TOKEN_DOMAIN: &str = "garimpo:data-source-token:v1";

const _: () = assert!(TOKEN_BYTES_MAX + seal::OVERHEAD_BYTES == 1054);

pub struct Token(zeroize::Zeroizing<String>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidToken;

impl std::fmt::Display for InvalidToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "a token is 1..={TOKEN_BYTES_MAX} printable ASCII characters")
    }
}

impl std::error::Error for InvalidToken {}

impl Token {
    pub fn parse(raw: &str) -> Result<Self, InvalidToken> {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.len() > TOKEN_BYTES_MAX
            || !trimmed.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(InvalidToken);
        }
        Ok(Self(zeroize::Zeroizing::new(trimmed.to_owned())))
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Token([REDACTED])")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Unreachable { reason: String },
    Redirected,
    NotGrafana,
    TokenRefused,
    NoUsableFeed,
}

impl Failure {
    #[must_use]
    pub const fn outcome(&self) -> database::types::data_sources::DataSourceCheckOutcome {
        match self {
            Self::Unreachable { .. } => {
                database::types::data_sources::DataSourceCheckOutcome::Unreachable
            },
            Self::Redirected => database::types::data_sources::DataSourceCheckOutcome::Redirected,
            Self::NotGrafana => database::types::data_sources::DataSourceCheckOutcome::NotGrafana,
            Self::TokenRefused => {
                database::types::data_sources::DataSourceCheckOutcome::TokenRefused
            },
            Self::NoUsableFeed => {
                database::types::data_sources::DataSourceCheckOutcome::NoUsableFeed
            },
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable { reason } => write!(formatter, "Grafana is unreachable: {reason}"),
            Self::Redirected => formatter.write_str(
                "the URL redirects, and the token is never sent on: use the URL it redirects to",
            ),
            Self::NotGrafana => formatter.write_str("the URL answers, but not as a Grafana"),
            Self::TokenRefused => formatter.write_str("Grafana refused the token"),
            Self::NoUsableFeed => formatter
                .write_str("Grafana lists no Loki, Prometheus or Tempo datasource to this token"),
        }
    }
}

impl std::error::Error for Failure {}

#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    pub base_url: &'a database::types::data_sources::DataSourceBaseUrl,
    pub token: &'a Token,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inspection {
    pub feeds: Vec<database::queries::data_sources::FoundFeed>,
    pub token_access: database::types::data_sources::DataSourceTokenAccess,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelQuery<'a> {
    pub uid: &'a database::types::data_sources::DataSourceFeedUid,
    pub feed_type: database::types::data_sources::DataSourceFeedType,
    pub label: Label<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label<'a> {
    Services,
    NamespacesOf(&'a [database::types::observability::ObservabilityServiceName]),
}

pub type Answer<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T, Failure>> + Send + 'a>>;

pub trait Connector: Send + Sync + 'static {
    fn inspect<'a>(&'a self, target: Target<'a>) -> Answer<'a, Inspection>;

    fn label_values<'a>(
        &'a self,
        target: Target<'a>,
        query: LabelQuery<'a>,
    ) -> Answer<'a, Vec<String>>;
}

#[derive(Debug)]
pub enum Error {
    Database(database::Error),
    Seal(seal::SealError),
    Open(seal::OpenError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => write!(formatter, "{error}"),
            Self::Seal(error) => write!(formatter, "a data source's token isn't sealed: {error}"),
            Self::Open(error) => write!(formatter, "a data source's token doesn't open: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<database::Error> for Error {
    fn from(error: database::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataSourceView {
    pub source: database::queries::data_sources::DataSourceRow,
    pub feeds: Vec<database::queries::data_sources::DataSourceFeedRow>,
}

pub struct ConnectRequest {
    pub name: database::types::data_sources::DataSourceName,
    pub base_url: database::types::data_sources::DataSourceBaseUrl,
    pub token: Token,
    pub allow_plain_http: bool,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectOutcome {
    Connected(Box<DataSourceView>),
    Failed(Failure),
    PlainHttpNotAllowed,
    NameTaken,
    TooManyDataSources,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    Checked { view: Box<DataSourceView>, failure: Option<Failure> },
    NotFound,
}

pub struct UpdateRequest {
    pub public_id: database::types::Uuidv7,
    pub name: database::types::data_sources::DataSourceName,
    pub enabled: bool,
    pub token: Option<Token>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    Updated(Box<DataSourceView>),
    Failed(Failure),
    NameTaken,
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectOutcome {
    Disconnected,
    UsedByProbes(Vec<database::queries::data_sources::FeedUser>),
    NotFound,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuggestedMapping {
    pub service_names: Vec<database::types::observability::ObservabilityServiceName>,
    pub namespaces: Vec<database::types::observability::KubernetesNamespace>,
    pub tempo_services: Vec<database::types::observability::ObservabilityServiceName>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestOutcome {
    Suggested(SuggestedMapping),
    Failed { data_source: String, feed: String, failure: Failure },
    ProjectNotFound,
    FeedNotFound(database::types::Uuidv7),
}

pub fn parse_base_url(
    raw: &str,
) -> Result<database::types::data_sources::DataSourceBaseUrl, database::types::DomainTextError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let host_start = trimmed.find("://").map_or(0, |at| at + "://".len());
    let host_end = trimmed[host_start..].find('/').map_or(trimmed.len(), |at| host_start + at);
    let (host, path) = trimmed.split_at(host_end);
    format!("{}{path}", host.to_ascii_lowercase()).parse()
}

fn bound_to(
    public_id: database::types::Uuidv7,
    base_url: &database::types::data_sources::DataSourceBaseUrl,
) -> Vec<u8> {
    format!("{TOKEN_DOMAIN}:{}:{}", *public_id, base_url.as_str()).into_bytes()
}

fn seal_token(
    cipher: &seal::Cipher,
    public_id: database::types::Uuidv7,
    base_url: &database::types::data_sources::DataSourceBaseUrl,
    token: &Token,
) -> Result<database::types::SealedBytea<seal::Sensitive>, seal::SealError> {
    let bound = bound_to(public_id, base_url);
    let sealed: seal::Ciphertext<seal::Sensitive> =
        seal::Seal::seal(&cipher.bound_to(&bound), token.expose())?;
    Ok(database::types::SealedBytea::from(&sealed))
}

pub fn open_token(
    cipher: &seal::Cipher,
    connection: &database::queries::data_sources::SealedConnection,
) -> Result<Token, seal::OpenError> {
    let bound = bound_to(connection.public_id, &connection.base_url);
    let opened: String = seal::Open::open(&cipher.bound_to(&bound), &connection.token)?;
    Ok(Token(zeroize::Zeroizing::new(opened)))
}

async fn view_in_tx(
    connection: &mut database::ReadConnection<'_>,
    source: database::queries::data_sources::DataSourceRow,
) -> Result<DataSourceView, database::Error> {
    let feeds = database::queries::data_sources::feeds_of(connection, source.id).await?;
    Ok(DataSourceView { source, feeds })
}

pub async fn list(pool: &database::Pool) -> Result<Vec<DataSourceView>, database::Error> {
    pool.read(async |connection| {
        let sources = database::queries::data_sources::list_data_sources(connection).await?;
        let mut feeds = database::queries::data_sources::list_feeds(connection).await?;
        Ok(sources
            .into_iter()
            .map(|source| {
                let feeds = feeds
                    .extract_if(.., |found| found.source.id == source.id)
                    .map(|found| found.feed)
                    .collect();
                DataSourceView { source, feeds }
            })
            .collect())
    })
    .await
}

pub async fn connect(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    connector: &dyn Connector,
    request: ConnectRequest,
) -> Result<ConnectOutcome, Error> {
    let ConnectRequest { name, base_url, token, allow_plain_http } = request;
    if !base_url.is_https() && !allow_plain_http {
        return Ok(ConnectOutcome::PlainHttpNotAllowed);
    }
    let found = match connector.inspect(Target { base_url: &base_url, token: &token }).await {
        Ok(found) => found,
        Err(failure) => return Ok(ConnectOutcome::Failed(failure)),
    };
    let public_id = database::types::Uuidv7::new(pool.now());
    let params = database::queries::data_sources::InsertDataSource {
        token: seal_token(cipher, public_id, &base_url, &token).map_err(Error::Seal)?,
        public_id,
        name,
        base_url,
        token_access: found.token_access,
    };
    let feeds = found.feeds;
    let connected = pool
        .write(async move |connection| {
            let source =
                database::queries::data_sources::insert_data_source(connection, &params).await?;
            let feeds =
                database::queries::data_sources::save_feeds(connection, source.id, &feeds).await?;
            Ok(DataSourceView { source, feeds })
        })
        .await;
    match connected {
        Ok(view) => Ok(ConnectOutcome::Connected(Box::new(view))),
        Err(error) if database::queries::data_sources::is_name_conflict(&error) => {
            Ok(ConnectOutcome::NameTaken)
        },
        Err(error) if database::queries::data_sources::is_limit_exceeded(&error) => {
            Ok(ConnectOutcome::TooManyDataSources)
        },
        Err(error) => Err(error.into()),
    }
}

pub async fn check(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    connector: &dyn Connector,
    public_id: database::types::Uuidv7,
) -> Result<CheckOutcome, Error> {
    let sealed = pool
        .read(async move |connection| {
            database::queries::data_sources::get_sealed_connection(connection, public_id).await
        })
        .await?;
    let Some(sealed) = sealed else {
        return Ok(CheckOutcome::NotFound);
    };
    let token = open_token(cipher, &sealed).map_err(Error::Open)?;
    let inspected = connector.inspect(Target { base_url: &sealed.base_url, token: &token }).await;
    let failure = inspected.as_ref().err().cloned();
    let checked_token = sealed.token;
    let saved = pool
        .write(async move |connection| {
            let Some(locked) =
                database::queries::data_sources::lock_data_source(connection, public_id).await?
            else {
                return Ok(None);
            };
            let current =
                database::queries::data_sources::get_sealed_connection(connection, public_id)
                    .await?;
            if current.is_none_or(|current| current.token != checked_token) {
                return Ok(Some((view_in_tx(connection, locked).await?, None)));
            }
            let source = match &inspected {
                Ok(found) => {
                    database::queries::data_sources::save_feeds(
                        connection,
                        locked.id,
                        &found.feeds,
                    )
                    .await?;
                    database::queries::data_sources::record_check(
                        connection,
                        locked.id,
                        database::types::data_sources::DataSourceCheckOutcome::Healthy,
                        Some(found.token_access),
                    )
                    .await?
                },
                Err(failure) => {
                    database::queries::data_sources::record_check(
                        connection,
                        locked.id,
                        failure.outcome(),
                        None,
                    )
                    .await?
                },
            };
            Ok(Some((view_in_tx(connection, source).await?, failure.clone())))
        })
        .await?;
    Ok(match saved {
        Some((view, failure)) => CheckOutcome::Checked { view: Box::new(view), failure },
        None => CheckOutcome::NotFound,
    })
}

pub async fn update(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    connector: &dyn Connector,
    request: UpdateRequest,
) -> Result<UpdateOutcome, Error> {
    let UpdateRequest { public_id, name, enabled, token } = request;
    let replaced = match token {
        None => None,
        Some(token) => {
            let current = pool
                .read(async move |connection| {
                    database::queries::data_sources::get_data_source(connection, public_id).await
                })
                .await?;
            let Some(current) = current else {
                return Ok(UpdateOutcome::NotFound);
            };
            let target = Target { base_url: &current.base_url, token: &token };
            let found = match connector.inspect(target).await {
                Ok(found) => found,
                Err(failure) => return Ok(UpdateOutcome::Failed(failure)),
            };
            let sealed = seal_token(cipher, public_id, &current.base_url, &token);
            Some((sealed.map_err(Error::Seal)?, found))
        },
    };
    let updated = pool
        .write(async move |connection| {
            let Some(locked) =
                database::queries::data_sources::lock_data_source(connection, public_id).await?
            else {
                return Ok(None);
            };
            let mut source = database::queries::data_sources::set_data_source_name_and_enabled(
                connection, locked.id, &name, enabled,
            )
            .await?;
            if let Some((sealed, found)) = &replaced {
                database::queries::data_sources::set_data_source_token(
                    connection, locked.id, sealed,
                )
                .await?;
                database::queries::data_sources::save_feeds(connection, locked.id, &found.feeds)
                    .await?;
                source = database::queries::data_sources::record_check(
                    connection,
                    locked.id,
                    database::types::data_sources::DataSourceCheckOutcome::Healthy,
                    Some(found.token_access),
                )
                .await?;
            }
            view_in_tx(connection, source).await.map(Some)
        })
        .await;
    match updated {
        Ok(Some(view)) => Ok(UpdateOutcome::Updated(Box::new(view))),
        Ok(None) => Ok(UpdateOutcome::NotFound),
        Err(error) if database::queries::data_sources::is_name_conflict(&error) => {
            Ok(UpdateOutcome::NameTaken)
        },
        Err(error) => Err(error.into()),
    }
}

pub async fn disconnect(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<DisconnectOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(locked) =
            database::queries::data_sources::lock_data_source(connection, public_id).await?
        else {
            return Ok(DisconnectOutcome::NotFound);
        };
        database::queries::data_sources::lock_feeds(connection, locked.id).await?;
        let users = database::queries::data_sources::list_feed_users(connection, locked.id).await?;
        if !users.is_empty() {
            return Ok(DisconnectOutcome::UsedByProbes(users));
        }
        database::queries::data_sources::delete_data_source(connection, locked.id).await?;
        Ok(DisconnectOutcome::Disconnected)
    })
    .await
}

fn matches_slug(slug: &str, value: &str) -> bool {
    value
        .strip_prefix(slug)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '_', '.']))
}

fn services_of(
    slug: &database::types::ProjectSlug,
    values: &[String],
) -> Vec<database::types::observability::ObservabilityServiceName> {
    let mut services: Vec<database::types::observability::ObservabilityServiceName> = values
        .iter()
        .filter(|value| matches_slug(slug.as_str(), value))
        .filter_map(|value| value.parse().ok())
        .collect();
    services.sort();
    services.dedup();
    services.truncate(database::types::observability::OBSERVABILITY_SERVICE_NAMES_MAX);
    services
}

pub async fn suggest_mapping(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    connector: &dyn Connector,
    project: &crate::observability::ProjectLookup,
    feeds: &[database::types::Uuidv7],
) -> Result<SuggestOutcome, Error> {
    assert!(feeds.len() <= SUGGESTION_FEEDS_MAX);
    let project = project.clone();
    let feeds = feeds.to_vec();
    let loaded = pool
        .read(async move |connection| {
            let Some(slug) = crate::observability::project_slug(connection, &project).await? else {
                return Ok(Err(SuggestOutcome::ProjectNotFound));
            };
            let mut chosen = Vec::with_capacity(feeds.len());
            for feed in &feeds {
                let Some(found) =
                    database::queries::data_sources::get_feed(connection, *feed).await?
                else {
                    return Ok(Err(SuggestOutcome::FeedNotFound(*feed)));
                };
                let sealed = database::queries::data_sources::get_sealed_connection(
                    connection,
                    found.source.public_id,
                )
                .await?;
                let Some(sealed) = sealed else {
                    return Ok(Err(SuggestOutcome::FeedNotFound(*feed)));
                };
                chosen.push((found, sealed));
            }
            Ok(Ok((slug, chosen)))
        })
        .await?;
    let (slug, chosen) = match loaded {
        Ok(loaded) => loaded,
        Err(outcome) => return Ok(outcome),
    };

    let mut suggested = SuggestedMapping::default();
    for (found, sealed) in &chosen {
        let token = open_token(cipher, sealed).map_err(Error::Open)?;
        let target = Target { base_url: &sealed.base_url, token: &token };
        if let Err(failure) =
            suggest_from(connector, target, &found.feed, &slug, &mut suggested).await
        {
            return Ok(SuggestOutcome::Failed {
                data_source: found.source.name.as_str().to_owned(),
                feed: found.feed.name.as_str().to_owned(),
                failure,
            });
        }
    }
    suggested.service_names.sort();
    suggested.service_names.dedup();
    suggested
        .service_names
        .truncate(database::types::observability::OBSERVABILITY_SERVICE_NAMES_MAX);
    suggested.namespaces.sort();
    suggested.namespaces.dedup();
    suggested.namespaces.truncate(SUGGESTED_NAMESPACES_MAX);
    suggested.tempo_services.sort();
    suggested.tempo_services.dedup();
    suggested
        .tempo_services
        .truncate(database::types::observability::OBSERVABILITY_SERVICE_NAMES_MAX);
    Ok(SuggestOutcome::Suggested(suggested))
}

async fn suggest_from(
    connector: &dyn Connector,
    target: Target<'_>,
    feed: &database::queries::data_sources::DataSourceFeedRow,
    slug: &database::types::ProjectSlug,
    suggested: &mut SuggestedMapping,
) -> Result<(), Failure> {
    let query = |label| LabelQuery { uid: &feed.uid, feed_type: feed.feed_type, label };
    let values = connector.label_values(target, query(Label::Services)).await?;
    let services = services_of(slug, &values);
    match feed.feed_type {
        database::types::data_sources::DataSourceFeedType::Tempo => {
            suggested.tempo_services.extend(services);
        },
        database::types::data_sources::DataSourceFeedType::Loki
        | database::types::data_sources::DataSourceFeedType::Prometheus => {
            if services.is_empty() {
                return Ok(());
            }
            let values =
                connector.label_values(target, query(Label::NamespacesOf(&services))).await?;
            suggested.namespaces.extend(values.iter().filter_map(|value| {
                value.parse::<database::types::observability::KubernetesNamespace>().ok()
            }));
            suggested.service_names.extend(services);
        },
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod testing {
    pub(crate) const TOKEN: &str = "glsa_notARealTokenButLongEnough_0a1b2c3d";

    pub(crate) struct FakeConnector {
        inspections:
            std::sync::Mutex<std::collections::VecDeque<Result<super::Inspection, super::Failure>>>,
        tokens: std::sync::Mutex<Vec<String>>,
        services: Vec<&'static str>,
        namespaces: Vec<&'static str>,
    }

    impl FakeConnector {
        pub(crate) fn answering(
            inspections: impl IntoIterator<Item = Result<super::Inspection, super::Failure>>,
        ) -> Self {
            Self {
                inspections: std::sync::Mutex::new(inspections.into_iter().collect()),
                tokens: std::sync::Mutex::default(),
                services: Vec::new(),
                namespaces: Vec::new(),
            }
        }

        pub(crate) fn with_labels(
            mut self,
            services: &[&'static str],
            namespaces: &[&'static str],
        ) -> Self {
            self.services = services.to_vec();
            self.namespaces = namespaces.to_vec();
            self
        }

        pub(crate) fn tokens(&self) -> Vec<String> {
            self.tokens.lock().unwrap().clone()
        }
    }

    impl super::Connector for FakeConnector {
        fn inspect<'a>(
            &'a self,
            target: super::Target<'a>,
        ) -> super::Answer<'a, super::Inspection> {
            self.tokens.lock().unwrap().push(target.token.expose().to_owned());
            let answer = self.inspections.lock().unwrap().pop_front().unwrap();
            Box::pin(async move { answer })
        }

        fn label_values<'a>(
            &'a self,
            target: super::Target<'a>,
            query: super::LabelQuery<'a>,
        ) -> super::Answer<'a, Vec<String>> {
            self.tokens.lock().unwrap().push(target.token.expose().to_owned());
            let values = match query.label {
                super::Label::Services => &self.services,
                super::Label::NamespacesOf(_) => &self.namespaces,
            };
            let values = values.iter().map(|&value| value.to_owned()).collect();
            Box::pin(async move { Ok(values) })
        }
    }

    pub(crate) fn inspection(feeds: &[(&str, &str)]) -> super::Inspection {
        super::Inspection {
            feeds: feeds
                .iter()
                .map(|(uid, plugin)| database::queries::data_sources::FoundFeed {
                    uid: uid.parse().unwrap(),
                    name: uid.parse().unwrap(),
                    feed_type: match *plugin {
                        "loki" => database::types::data_sources::DataSourceFeedType::Loki,
                        "tempo" => database::types::data_sources::DataSourceFeedType::Tempo,
                        _ => database::types::data_sources::DataSourceFeedType::Prometheus,
                    },
                })
                .collect(),
            token_access: database::types::data_sources::DataSourceTokenAccess::Viewer,
        }
    }

    pub(crate) fn request(name: &str) -> super::ConnectRequest {
        super::ConnectRequest {
            name: name.parse().unwrap(),
            base_url: super::parse_base_url("https://Grafana.example.com/").unwrap(),
            token: super::Token::parse(TOKEN).unwrap(),
            allow_plain_http: false,
        }
    }

    pub(crate) async fn connected(
        pool: &database::Pool,
        name: &str,
        feeds: &[(&str, &str)],
    ) -> super::DataSourceView {
        let connector = FakeConnector::answering([Ok(inspection(feeds))]);
        let cipher = seal::testing::cipher();
        let outcome = database::within(
            database::Budget::of(1),
            super::connect(pool, &cipher, &connector, request(name)),
        )
        .await
        .unwrap();
        let super::ConnectOutcome::Connected(view) = outcome else {
            panic!("expected a connected data source, got {outcome:?}");
        };
        *view
    }
}

#[cfg(test)]
mod tests {
    const TOKEN: &str = crate::data_sources::testing::TOKEN;

    const PROJECT_AND_PROBE: &str =
        "INSERT INTO projects (public_id, slug, github_owner, github_repo, github_repo_id,
             installation_id, default_branch, visibility, trusted_authors_only, trusted_authors,
             allow_forks, default_labels, enabled, created_at, updated_at)
         VALUES (uuidv7(), 'elo', 'acme', 'elo', 1, 1, 'main', 'private', false, '{}', false,
             '{}', true, now(), now());
         INSERT INTO project_probes (public_id, project_id, name, kind, feed_type, feed_id, query,
             window_seconds, severity, enabled, created_at, updated_at)
         SELECT '01900000-0000-7000-8000-0000000000fd'::uuidv7, p.id, 'errors', 'logs', 'loki',
                f.id, '{app=\"elo\"}', 300, 'warning', true, now(), now()
           FROM projects p, data_source_feeds f WHERE f.uid = 'loki';";

    async fn setup() -> (database::testing::TestDatabase, database::Pool, tokio_postgres::Client) {
        let test_database = database::testing::test_database().await;
        let pool = database::testing::pool(
            test_database.url(),
            std::num::NonZeroU16::new(2).unwrap(),
            database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        (test_database, pool, client)
    }

    async fn count(client: &tokio_postgres::Client, table: &str) -> i64 {
        client.query_one(&format!("SELECT count(*) FROM {table}"), &[]).await.unwrap().get(0)
    }

    fn within<F: Future>(transactions: u8, future: F) -> impl Future<Output = F::Output> {
        database::within(database::Budget::of(transactions.into()), future)
    }

    #[test]
    fn a_token_is_printable_ascii_and_never_shows() {
        let token = super::Token::parse(&format!(" {TOKEN}\n")).unwrap();
        assert_eq!(token.expose(), TOKEN);
        assert_eq!(format!("{token:?}"), "Token([REDACTED])");
        let most = "a".repeat(super::TOKEN_BYTES_MAX);
        assert!(super::Token::parse(&most).is_ok());
        for bad in ["", "  ", "two words", "caf\u{e9}", &format!("{most}a")] {
            assert_eq!(super::Token::parse(bad).unwrap_err(), super::InvalidToken, "{bad:?}");
        }
    }

    #[test]
    fn a_base_url_loses_its_last_slash_and_its_capitals() {
        let parsed = |raw| super::parse_base_url(raw).unwrap().into_string();
        assert_eq!(parsed(" https://Grafana.Example.com/ "), "https://grafana.example.com");
        assert_eq!(parsed("HTTPS://host:3000/Sub/"), "https://host:3000/Sub");
    }

    #[test]
    fn a_service_matches_a_slug_as_a_whole_word() {
        let slug: database::types::ProjectSlug = "elo".parse().unwrap();
        let values: Vec<String> =
            ["elo", "elo-signet", "elo_web", "elo.api", "elodie", "my-elo", "el"]
                .map(str::to_owned)
                .to_vec();
        let found = super::services_of(&slug, &values);
        let names: Vec<&str> = found
            .iter()
            .map(database::types::observability::ObservabilityServiceName::as_str)
            .collect();
        assert_eq!(names, ["elo", "elo-signet", "elo.api", "elo_web"]);

        let max = database::types::observability::OBSERVABILITY_SERVICE_NAMES_MAX;
        let many: Vec<String> = (0..=max).map(|index| format!("elo-{index}")).collect();
        assert_eq!(super::services_of(&slug, &many).len(), max);
    }

    #[tokio::test]
    async fn a_failed_connect_saves_nothing_and_says_which_failure_it_was() {
        let (_test_database, pool, client) = setup().await;
        let cipher = seal::testing::cipher();
        let failures = [
            super::Failure::Unreachable { reason: "connection refused".to_owned() },
            super::Failure::Redirected,
            super::Failure::NotGrafana,
            super::Failure::TokenRefused,
            super::Failure::NoUsableFeed,
        ];
        let mut said = std::collections::BTreeSet::new();
        for failure in failures {
            let connector =
                crate::data_sources::testing::FakeConnector::answering([Err(failure.clone())]);
            let request = crate::data_sources::testing::request("homelab");
            let outcome =
                within(1, super::connect(&pool, &cipher, &connector, request)).await.unwrap();
            assert_eq!(outcome, super::ConnectOutcome::Failed(failure.clone()));
            assert!(said.insert(failure.to_string()));
        }
        assert_eq!(said.len(), 5);
        assert_eq!(count(&client, "data_sources").await, 0);
        assert_eq!(count(&client, "data_source_feeds").await, 0);
    }

    #[tokio::test]
    async fn plain_http_without_the_opt_in_never_sees_the_token() {
        let (_test_database, pool, client) = setup().await;
        let cipher = seal::testing::cipher();
        let connector = crate::data_sources::testing::FakeConnector::answering([Ok(
            crate::data_sources::testing::inspection(&[("loki", "loki")]),
        )]);
        let request = |allow_plain_http| super::ConnectRequest {
            base_url: super::parse_base_url("http://grafana.monitoring.svc").unwrap(),
            allow_plain_http,
            ..crate::data_sources::testing::request("homelab")
        };
        let refused =
            within(1, super::connect(&pool, &cipher, &connector, request(false))).await.unwrap();
        assert_eq!(refused, super::ConnectOutcome::PlainHttpNotAllowed);
        assert_eq!(connector.tokens(), Vec::<String>::new());
        assert_eq!(count(&client, "data_sources").await, 0);

        let allowed =
            within(1, super::connect(&pool, &cipher, &connector, request(true))).await.unwrap();
        assert!(matches!(allowed, super::ConnectOutcome::Connected(_)), "{allowed:?}");
        assert_eq!(connector.tokens(), [TOKEN]);
    }

    #[tokio::test]
    async fn a_saved_token_is_sealed_to_its_own_row() {
        let (_test_database, pool, client) = setup().await;
        let cipher = seal::testing::cipher();
        for name in ["first", "second"] {
            let view =
                crate::data_sources::testing::connected(&pool, name, &[("loki", "loki")]).await;
            assert!(!format!("{view:?}").contains(TOKEN));
        }
        let sealed: Vec<u8> =
            client.query_one("SELECT token FROM data_sources LIMIT 1", &[]).await.unwrap().get(0);
        assert!(!sealed.windows(TOKEN.len()).any(|bytes| bytes == TOKEN.as_bytes()));

        let first = within(1, super::list(&pool)).await.unwrap().remove(0).source.public_id;
        let check = async || {
            let connector = crate::data_sources::testing::FakeConnector::answering([Ok(
                crate::data_sources::testing::inspection(&[("loki", "loki")]),
            )]);
            let outcome = within(2, super::check(&pool, &cipher, &connector, first)).await;
            (outcome, connector.tokens())
        };
        let (outcome, tokens) = check().await;
        assert!(matches!(outcome, Ok(super::CheckOutcome::Checked { failure: None, .. })));
        assert_eq!(tokens, [TOKEN]);

        client
            .batch_execute(
                "UPDATE data_sources SET token =
                   (SELECT other.token FROM data_sources other WHERE other.name = 'second')
                 WHERE name = 'first'",
            )
            .await
            .unwrap();
        let (outcome, tokens) = check().await;
        let error = outcome.unwrap_err();
        assert!(matches!(error, super::Error::Open(_)), "{error:?}");
        assert!(!format!("{error} {error:?}").contains(TOKEN));
        assert_eq!(tokens, Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_failed_check_is_recorded_and_keeps_the_feeds() {
        let (_test_database, pool, _client) = setup().await;
        let cipher = seal::testing::cipher();
        let view =
            crate::data_sources::testing::connected(&pool, "homelab", &[("loki", "loki")]).await;
        let connector = crate::data_sources::testing::FakeConnector::answering([Err(
            super::Failure::TokenRefused,
        )]);
        let checked = within(2, super::check(&pool, &cipher, &connector, view.source.public_id))
            .await
            .unwrap();
        let super::CheckOutcome::Checked { view: after, failure } = checked else {
            panic!("expected a check");
        };
        assert_eq!(failure, Some(super::Failure::TokenRefused));
        assert_eq!(
            after.source.last_check_outcome,
            database::types::data_sources::DataSourceCheckOutcome::TokenRefused
        );
        assert_eq!(after.feeds, view.feeds);
    }

    struct ReplacedMeanwhile {
        pool: database::Pool,
        public_id: database::types::Uuidv7,
    }

    impl super::Connector for ReplacedMeanwhile {
        fn inspect<'a>(&'a self, _: super::Target<'a>) -> super::Answer<'a, super::Inspection> {
            Box::pin(async move {
                let connector = crate::data_sources::testing::FakeConnector::answering([Ok(
                    crate::data_sources::testing::inspection(&[("tempo", "tempo")]),
                )]);
                let request = super::UpdateRequest {
                    public_id: self.public_id,
                    name: "homelab".parse().unwrap(),
                    enabled: true,
                    token: Some(super::Token::parse("glsa_another").unwrap()),
                };
                let cipher = seal::testing::cipher();
                let updated =
                    super::update(&self.pool, &cipher, &connector, request).await.unwrap();
                assert!(matches!(updated, super::UpdateOutcome::Updated(_)), "{updated:?}");
                Err(super::Failure::TokenRefused)
            })
        }

        fn label_values<'a>(
            &'a self,
            _: super::Target<'a>,
            _: super::LabelQuery<'a>,
        ) -> super::Answer<'a, Vec<String>> {
            unreachable!("a check reads no labels")
        }
    }

    #[tokio::test]
    async fn a_check_of_a_token_that_was_replaced_meanwhile_records_nothing() {
        let (_test_database, pool, _client) = setup().await;
        let cipher = seal::testing::cipher();
        let view =
            crate::data_sources::testing::connected(&pool, "homelab", &[("loki", "loki")]).await;
        let public_id = view.source.public_id;
        let connector = ReplacedMeanwhile { pool: pool.clone(), public_id };
        let checked = within(4, super::check(&pool, &cipher, &connector, public_id)).await.unwrap();
        let super::CheckOutcome::Checked { view: after, failure } = checked else {
            panic!("expected a check");
        };
        assert_eq!(failure, None);
        assert_eq!(
            after.source.last_check_outcome,
            database::types::data_sources::DataSourceCheckOutcome::Healthy
        );
        let feeds: Vec<&str> = after.feeds.iter().map(|feed| feed.uid.as_str()).collect();
        assert_eq!(feeds, ["tempo"]);
    }

    #[tokio::test]
    async fn a_replaced_token_is_checked_before_it_is_saved() {
        let (_test_database, pool, client) = setup().await;
        let cipher = seal::testing::cipher();
        let view =
            crate::data_sources::testing::connected(&pool, "homelab", &[("loki", "loki")]).await;
        let token = async || -> Vec<u8> {
            client.query_one("SELECT token FROM data_sources", &[]).await.unwrap().get(0)
        };
        let request = |name: &str| super::UpdateRequest {
            public_id: view.source.public_id,
            name: name.parse().unwrap(),
            enabled: false,
            token: Some(super::Token::parse("glsa_another").unwrap()),
        };
        let before = token().await;
        let connector = crate::data_sources::testing::FakeConnector::answering([
            Err(super::Failure::TokenRefused),
            Ok(crate::data_sources::testing::inspection(&[("tempo", "tempo")])),
        ]);
        let refused =
            within(2, super::update(&pool, &cipher, &connector, request("renamed"))).await.unwrap();
        assert_eq!(refused, super::UpdateOutcome::Failed(super::Failure::TokenRefused));
        assert_eq!(token().await, before);
        let kept = within(1, super::list(&pool)).await.unwrap().remove(0);
        assert_eq!((kept.source.name.as_str(), kept.source.enabled), ("homelab", true));

        let replaced =
            within(2, super::update(&pool, &cipher, &connector, request("renamed"))).await.unwrap();
        let super::UpdateOutcome::Updated(after) = replaced else {
            panic!("expected an update");
        };
        assert_ne!(token().await, before);
        assert_eq!((after.source.name.as_str(), after.source.enabled), ("renamed", false));
        let feeds: Vec<&str> = after.feeds.iter().map(|feed| feed.uid.as_str()).collect();
        assert_eq!(feeds, ["tempo"]);
        assert_eq!(connector.tokens(), ["glsa_another", "glsa_another"]);
    }

    #[tokio::test]
    async fn disconnecting_a_source_that_probes_use_names_them_and_keeps_it() {
        let (_test_database, pool, client) = setup().await;
        let view =
            crate::data_sources::testing::connected(&pool, "homelab", &[("loki", "loki")]).await;
        client.batch_execute(PROJECT_AND_PROBE).await.unwrap();

        let disconnect =
            async || within(1, super::disconnect(&pool, view.source.public_id)).await.unwrap();
        let super::DisconnectOutcome::UsedByProbes(users) = disconnect().await else {
            panic!("expected a refusal");
        };
        let named: Vec<(&str, &str)> = users
            .iter()
            .map(|user| (user.project_slug.as_str(), user.probe_name.as_str()))
            .collect();
        assert_eq!(named, [("elo", "errors")]);
        assert_eq!(count(&client, "data_sources").await, 1);

        client.batch_execute("DELETE FROM project_probes").await.unwrap();
        assert_eq!(disconnect().await, super::DisconnectOutcome::Disconnected);
        assert_eq!(count(&client, "data_sources").await, 0);
        assert_eq!(count(&client, "data_source_feeds").await, 0);
        assert_eq!(disconnect().await, super::DisconnectOutcome::NotFound);
    }

    #[tokio::test]
    async fn a_mapping_is_suggested_from_the_services_that_carry_the_slug() {
        let (_test_database, pool, client) = setup().await;
        let feeds = [("loki", "loki"), ("tempo", "tempo")];
        let view = crate::data_sources::testing::connected(&pool, "homelab", &feeds).await;
        client.batch_execute(PROJECT_AND_PROBE).await.unwrap();
        let cipher = seal::testing::cipher();
        let connector = crate::data_sources::testing::FakeConnector::answering([])
            .with_labels(&["garimpo", "elo-signet", "elo"], &["prod", "default", "prod"]);
        let ids: Vec<database::types::Uuidv7> =
            view.feeds.iter().map(|feed| feed.public_id).collect();
        let suggest = async |slug: &str| {
            let project = crate::observability::ProjectLookup::Slug(slug.parse().unwrap());
            within(1, super::suggest_mapping(&pool, &cipher, &connector, &project, &ids))
                .await
                .unwrap()
        };

        let super::SuggestOutcome::Suggested(found) = suggest("elo").await else {
            panic!("expected a suggestion");
        };
        let services: Vec<&str> = found
            .service_names
            .iter()
            .map(database::types::observability::ObservabilityServiceName::as_str)
            .collect();
        let namespaces: Vec<&str> = found
            .namespaces
            .iter()
            .map(database::types::observability::KubernetesNamespace::as_str)
            .collect();
        let tempo: Vec<&str> = found
            .tempo_services
            .iter()
            .map(database::types::observability::ObservabilityServiceName::as_str)
            .collect();
        assert_eq!(services, ["elo", "elo-signet"]);
        assert_eq!(namespaces, ["default", "prod"]);
        assert_eq!(tempo, ["elo", "elo-signet"]);
        assert_eq!(suggest("absent").await, super::SuggestOutcome::ProjectNotFound);
        assert_eq!(count(&client, "project_observability").await, 0);
    }
}
