const CHECK_LIMITS: crate::sentinel::http::Limits = crate::sentinel::http::Limits {
    timeout: std::time::Duration::from_secs(5),
    response_bytes_max: 4 * 1024 * 1024,
};

const SIGNAL_LIMITS: crate::sentinel::http::Limits = crate::sentinel::http::Limits {
    timeout: std::time::Duration::from_secs(15),
    response_bytes_max: 8 * 1024 * 1024,
};

const SERVICE_LABEL: &str = "service_name";
const NAMESPACE_LABELS: [&str; 2] = ["namespace", "k8s_namespace_name"];
const TEMPO_SERVICE_TAG: &str = "resource.service.name";

pub struct GrafanaConnector {
    tls: std::sync::Mutex<crate::github::client::SharedTls>,
}

impl GrafanaConnector {
    #[must_use]
    pub const fn new(tls: crate::github::client::SharedTls) -> Self {
        Self { tls: std::sync::Mutex::new(tls) }
    }

    pub fn grafana(
        &self,
        target: features::data_sources::Target<'_>,
        limits: crate::sentinel::http::Limits,
    ) -> Result<crate::sentinel::grafana::Grafana, crate::sentinel::http::Error> {
        let endpoint = crate::sentinel::http::parse_endpoint(target.base_url.as_str())?;
        let token = crate::sentinel::http::Token::new(target.token.expose())?;
        let client = {
            let mut tls = self.tls.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            crate::sentinel::http::Client::bounded(
                endpoint,
                &mut tls,
                token,
                crate::sentinel::grafana::ACCEPT,
                limits,
            )?
        };
        let client = if target.base_url.is_https() { client } else { client.private_hosts_only() };
        Ok(crate::sentinel::grafana::Grafana::new(client))
    }

    async fn inspect_grafana(
        &self,
        target: features::data_sources::Target<'_>,
    ) -> Result<features::data_sources::Inspection, features::data_sources::Failure> {
        let grafana =
            self.grafana(target, CHECK_LIMITS).map_err(|error| unreachable_because(&error))?;
        check_health(&grafana).await?;
        let listed = grafana.datasources().await.map_err(|error| token_failure(&error))?;
        let feeds = usable_feeds(listed);
        if feeds.is_empty() {
            return Err(features::data_sources::Failure::NoUsableFeed);
        }
        let kept_max = usize::from(database::queries::data_sources::FEEDS_PER_DATA_SOURCE_MAX);
        if feeds.len() > kept_max {
            tracing::warn!(
                base_url = target.base_url.as_str(),
                found = feeds.len(),
                kept_max,
                "a Grafana has more feeds than garimpo keeps"
            );
        }
        let token_access = match grafana.token_reach().await {
            Ok(sentinel::sources::TokenReach::ReadsOnly) => {
                database::types::data_sources::DataSourceTokenAccess::Viewer
            },
            Ok(sentinel::sources::TokenReach::Changes) => {
                database::types::data_sources::DataSourceTokenAccess::Elevated
            },
            Err(_) => database::types::data_sources::DataSourceTokenAccess::Unknown,
        };
        Ok(features::data_sources::Inspection { feeds, token_access })
    }

    async fn label_values_of(
        &self,
        target: features::data_sources::Target<'_>,
        query: features::data_sources::LabelQuery<'_>,
    ) -> Result<Vec<String>, features::data_sources::Failure> {
        let grafana =
            self.grafana(target, CHECK_LIMITS).map_err(|error| unreachable_because(&error))?;
        let uid = datasource_uid(query.uid);
        match query.label {
            features::data_sources::Label::Services => {
                label_values(&grafana, &uid, query.feed_type, SERVICE_LABEL, None).await
            },
            features::data_sources::Label::NamespacesOf(services) => {
                let selector = services_selector(services);
                for label in NAMESPACE_LABELS {
                    let found =
                        label_values(&grafana, &uid, query.feed_type, label, Some(&selector))
                            .await?;
                    if !found.is_empty() {
                        return Ok(found);
                    }
                }
                Ok(Vec::new())
            },
        }
    }
}

async fn check_health(
    grafana: &crate::sentinel::grafana::Grafana,
) -> Result<(), features::data_sources::Failure> {
    let database = grafana.health().await.map_err(|error| health_failure(&error))?;
    if database != "ok" {
        return Err(features::data_sources::Failure::Unreachable {
            reason: "it says that its own database isn't ok".to_owned(),
        });
    }
    Ok(())
}

fn datasource_uid(
    uid: &database::types::data_sources::DataSourceFeedUid,
) -> sentinel::config::DatasourceUid {
    sentinel::config::DatasourceUid::parse(uid.as_str())
        .unwrap_or_else(|error| unreachable!("DataSourceFeedUid is a valid DatasourceUid: {error}"))
}

async fn label_values(
    grafana: &crate::sentinel::grafana::Grafana,
    uid: &sentinel::config::DatasourceUid,
    feed_type: database::types::data_sources::DataSourceFeedType,
    label: &str,
    selector: Option<&str>,
) -> Result<Vec<String>, features::data_sources::Failure> {
    match feed_type {
        database::types::data_sources::DataSourceFeedType::Loki => {
            grafana.loki_label_values(uid, label, selector).await
        },
        database::types::data_sources::DataSourceFeedType::Prometheus => {
            grafana.prometheus_label_values(uid, label, selector).await
        },
        database::types::data_sources::DataSourceFeedType::Tempo => {
            grafana.tempo_tag_values(uid, TEMPO_SERVICE_TAG).await
        },
    }
    .map_err(|error| token_failure(&error))
}

fn services_selector(
    services: &[database::types::observability::ObservabilityServiceName],
) -> String {
    let names: Vec<String> =
        services.iter().map(|service| regex_escape(service.as_str())).collect();
    format!("{{{SERVICE_LABEL}=~\"{}\"}}", sentinel::config::escape_logql(&names.join("|")))
}

fn regex_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii_punctuation() && !matches!(character, '_' | '-') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn usable_feeds(
    listed: Vec<sentinel::sources::Datasource>,
) -> Vec<database::queries::data_sources::FoundFeed> {
    let mut seen = std::collections::BTreeSet::new();
    listed
        .into_iter()
        .filter_map(|found| {
            let feed_type = match found.plugin.as_str() {
                "prometheus" => database::types::data_sources::DataSourceFeedType::Prometheus,
                "loki" => database::types::data_sources::DataSourceFeedType::Loki,
                "tempo" => database::types::data_sources::DataSourceFeedType::Tempo,
                _ => return None,
            };
            let uid: database::types::data_sources::DataSourceFeedUid = found.uid.parse().ok()?;
            if !seen.insert(found.uid.clone()) {
                return None;
            }
            let name = found.name.parse().or_else(|_| found.uid.parse()).ok()?;
            Some(database::queries::data_sources::FoundFeed { uid, name, feed_type })
        })
        .collect()
}

fn unreachable_because(error: &impl std::fmt::Display) -> features::data_sources::Failure {
    features::data_sources::Failure::Unreachable { reason: error.to_string() }
}

fn answered(status: http::StatusCode) -> features::data_sources::Failure {
    features::data_sources::Failure::Unreachable { reason: format!("it answered {status}") }
}

fn health_failure(error: &crate::sentinel::grafana::Error) -> features::data_sources::Failure {
    match error {
        crate::sentinel::grafana::Error::Http(crate::sentinel::http::Error::Status {
            status,
            ..
        }) => {
            if status.is_redirection() {
                features::data_sources::Failure::Redirected
            } else if status.is_server_error() {
                answered(*status)
            } else {
                features::data_sources::Failure::NotGrafana
            }
        },
        crate::sentinel::grafana::Error::Http(error) => unreachable_because(error),
        crate::sentinel::grafana::Error::Source(_) | crate::sentinel::grafana::Error::Time(_) => {
            features::data_sources::Failure::NotGrafana
        },
    }
}

fn token_failure(error: &crate::sentinel::grafana::Error) -> features::data_sources::Failure {
    match error {
        crate::sentinel::grafana::Error::Http(crate::sentinel::http::Error::Status {
            status,
            ..
        }) => {
            if status.is_redirection() {
                features::data_sources::Failure::Redirected
            } else if matches!(
                *status,
                http::StatusCode::UNAUTHORIZED | http::StatusCode::FORBIDDEN
            ) {
                features::data_sources::Failure::TokenRefused
            } else {
                answered(*status)
            }
        },
        crate::sentinel::grafana::Error::Http(error) => unreachable_because(error),
        crate::sentinel::grafana::Error::Source(
            error @ (sentinel::sources::SourceError::TooMany { .. }
            | sentinel::sources::SourceError::TooLarge { .. }),
        ) => unreachable_because(error),
        crate::sentinel::grafana::Error::Source(_) | crate::sentinel::grafana::Error::Time(_) => {
            features::data_sources::Failure::NotGrafana
        },
    }
}

impl features::data_sources::Connector for GrafanaConnector {
    fn inspect<'a>(
        &'a self,
        target: features::data_sources::Target<'a>,
    ) -> features::data_sources::Answer<'a, features::data_sources::Inspection> {
        Box::pin(self.inspect_grafana(target))
    }

    fn label_values<'a>(
        &'a self,
        target: features::data_sources::Target<'a>,
        query: features::data_sources::LabelQuery<'a>,
    ) -> features::data_sources::Answer<'a, Vec<String>> {
        Box::pin(self.label_values_of(target, query))
    }
}

fn unread(error: &crate::sentinel::grafana::Error) -> features::signals::Unread {
    match error {
        crate::sentinel::grafana::Error::Http(crate::sentinel::http::Error::Status {
            status,
            excerpt,
            ..
        }) if matches!(
            *status,
            http::StatusCode::BAD_REQUEST
                | http::StatusCode::URI_TOO_LONG
                | http::StatusCode::UNPROCESSABLE_ENTITY
        ) =>
        {
            let reason = if excerpt.is_empty() { status.to_string() } else { excerpt.clone() };
            features::signals::Unread::Rejected(reason)
        },
        crate::sentinel::grafana::Error::Http(crate::sentinel::http::Error::Transport(
            crate::github::client::TransportError::TooLarge { .. },
        ))
        | crate::sentinel::grafana::Error::Source(
            sentinel::sources::SourceError::TooMany { .. }
            | sentinel::sources::SourceError::TooLarge { .. },
        ) => features::signals::Unread::TooLarge,
        error => features::signals::Unread::Failed(token_failure(error)),
    }
}

struct Feed {
    grafana: crate::sentinel::grafana::Grafana,
    uid: sentinel::config::DatasourceUid,
    range: crate::sentinel::grafana::Range,
}

impl GrafanaConnector {
    async fn feed(
        &self,
        place: features::signals::Place<'_>,
    ) -> Result<Feed, features::signals::Unread> {
        let grafana = self
            .grafana(place.target, SIGNAL_LIMITS)
            .map_err(|error| features::signals::Unread::Failed(unreachable_because(&error)))?;
        check_health(&grafana).await.map_err(features::signals::Unread::Failed)?;
        let range = crate::sentinel::grafana::Range {
            start: place.window.start(),
            end: place.window.end(),
        };
        Ok(Feed { grafana, uid: datasource_uid(place.uid), range })
    }
}

impl features::signals::SignalReader for GrafanaConnector {
    fn metric_names<'a>(
        &'a self,
        place: features::signals::Place<'a>,
        scoped: &'a sentinel::scope::ScopedPromql,
    ) -> features::signals::Reading<'a, Vec<String>> {
        Box::pin(async move {
            let Feed { grafana, uid, range } = self.feed(place).await?;
            grafana.metric_names(&uid, scoped, range).await.map_err(|error| unread(&error))
        })
    }

    fn described_series<'a>(
        &'a self,
        place: features::signals::Place<'a>,
        scoped: &'a sentinel::scope::ScopedPromql,
        limit: u32,
    ) -> features::signals::Reading<'a, features::signals::DescribedSeries> {
        Box::pin(async move {
            let Feed { grafana, uid, range } = self.feed(place).await?;
            let series = grafana
                .metric_series(&uid, scoped, range, limit)
                .await
                .map_err(|error| unread(&error))?;
            let types = match grafana.metric_types(&uid).await {
                Ok(types) => types,
                Err(error) => {
                    tracing::warn!(%error, "a feed doesn't tell the types of its metrics");
                    features::signals::MetricTypes::new()
                },
            };
            Ok(features::signals::DescribedSeries { series, types })
        })
    }

    fn metrics<'a>(
        &'a self,
        place: features::signals::Place<'a>,
        scoped: &'a sentinel::scope::ScopedPromql,
        step: std::num::NonZeroU32,
        limit: u32,
    ) -> features::signals::Reading<'a, Vec<sentinel::sources::Series>> {
        Box::pin(async move {
            let Feed { grafana, uid, range } = self.feed(place).await?;
            grafana
                .metrics_range(&uid, scoped, range, step, limit)
                .await
                .map_err(|error| unread(&error))
        })
    }

    fn log_streams<'a>(
        &'a self,
        place: features::signals::Place<'a>,
        scoped: &'a sentinel::scope::ScopedLogql,
    ) -> features::signals::Reading<'a, Vec<features::signals::Labels>> {
        Box::pin(async move {
            let Feed { grafana, uid, range } = self.feed(place).await?;
            grafana.log_streams(&uid, scoped, range).await.map_err(|error| unread(&error))
        })
    }

    fn log_lines<'a>(
        &'a self,
        place: features::signals::Place<'a>,
        scoped: &'a sentinel::scope::ScopedLogql,
        limit: u32,
    ) -> features::signals::Reading<'a, Vec<sentinel::sources::StreamLine>> {
        Box::pin(async move {
            let Feed { grafana, uid, range } = self.feed(place).await?;
            grafana.log_lines(&uid, scoped, range, limit).await.map_err(|error| unread(&error))
        })
    }

    fn log_counts<'a>(
        &'a self,
        place: features::signals::Place<'a>,
        scoped: &'a sentinel::scope::ScopedLogql,
        counted: std::time::Duration,
        step: std::num::NonZeroU32,
    ) -> features::signals::Reading<'a, Vec<sentinel::sources::Series>> {
        Box::pin(async move {
            let Feed { grafana, uid, range } = self.feed(place).await?;
            grafana
                .log_counts(&uid, scoped, range, counted, step)
                .await
                .map_err(|error| unread(&error))
        })
    }

    fn spans<'a>(
        &'a self,
        place: features::signals::Place<'a>,
        scoped: &'a sentinel::scope::ScopedTraceql,
        traces: u32,
        spans_per_trace: u32,
    ) -> features::signals::Reading<'a, sentinel::sources::FoundSpans> {
        Box::pin(async move {
            let Feed { grafana, uid, range } = self.feed(place).await?;
            grafana
                .spans(&uid, scoped, range, traces, spans_per_trace)
                .await
                .map_err(|error| unread(&error))
        })
    }
}

#[cfg(test)]
mod tests {
    use features::data_sources::Connector as _;

    const TOKEN: &str = "glsa_notARealTokenButLongEnough_0a1b2c3d";
    const HEALTH: &str = r#"{"database":"ok","version":"13.3.1"}"#;
    const DATASOURCES: &str = r#"[
        {"uid":"loki","name":"Loki","type":"loki"},
        {"uid":"mimir","name":"Mimir","type":"prometheus"},
        {"uid":"pg","name":"Postgres","type":"grafana-postgresql-datasource"},
        {"uid":"not a uid","name":"Odd","type":"loki"},
        {"uid":"tempo","name":"","type":"tempo"},
        {"uid":"loki","name":"Twice","type":"loki"}
    ]"#;
    const VIEWER: &str = r#"{"datasources:query":["datasources:*"],"dashboards:read":["*"]}"#;

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Seen {
        target: String,
        token: Option<String>,
    }

    struct FakeGrafana {
        url: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<Seen>>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl Drop for FakeGrafana {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    impl FakeGrafana {
        async fn answering(
            answer: impl Fn(&str) -> (u16, String) + Clone + Send + Sync + 'static,
        ) -> Self {
            let seen: std::sync::Arc<std::sync::Mutex<Vec<Seen>>> = std::sync::Arc::default();
            let log = std::sync::Arc::clone(&seen);
            let app = axum::Router::new().fallback(move |request: axum::extract::Request| {
                let target = request.uri().to_string();
                let token = request
                    .headers()
                    .get(http::header::AUTHORIZATION)
                    .map(|value| value.to_str().unwrap().to_owned());
                let (status, body) = answer(&target);
                log.lock().unwrap().push(Seen { target, token });
                async move {
                    http::Response::builder()
                        .status(status)
                        .header(http::header::LOCATION, "/login")
                        .body(axum::body::Body::from(body))
                        .unwrap()
                }
            });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            Self { url, seen, task }
        }

        async fn healthy() -> Self {
            Self::answering(healthy).await
        }

        fn seen(&self) -> Vec<Seen> {
            self.seen.lock().unwrap().clone()
        }
    }

    fn healthy(target: &str) -> (u16, String) {
        let body = match target {
            "/api/health" => HEALTH,
            "/api/datasources" => DATASOURCES,
            "/api/access-control/user/permissions" => VIEWER,
            _ => return (404, String::new()),
        };
        (200, body.to_owned())
    }

    fn connector() -> super::GrafanaConnector {
        super::GrafanaConnector::new(crate::github::client::SharedTls::default())
    }

    async fn inspect(
        url: &str,
    ) -> Result<features::data_sources::Inspection, features::data_sources::Failure> {
        let token = features::data_sources::Token::parse(TOKEN).unwrap();
        let base_url = features::data_sources::parse_base_url(url).unwrap();
        let target = features::data_sources::Target { base_url: &base_url, token: &token };
        connector().inspect(target).await
    }

    #[tokio::test]
    async fn a_grafana_is_found_before_it_is_given_the_token() {
        let grafana = FakeGrafana::healthy().await;
        let found = inspect(&grafana.url).await.unwrap();

        let feeds: Vec<(&str, &str, &str)> = found
            .feeds
            .iter()
            .map(|feed| (feed.uid.as_str(), feed.name.as_str(), feed.feed_type.label()))
            .collect();
        assert_eq!(
            feeds,
            [
                ("loki", "Loki", "loki"),
                ("mimir", "Mimir", "prometheus"),
                ("tempo", "tempo", "tempo")
            ]
        );
        assert_eq!(
            found.token_access,
            database::types::data_sources::DataSourceTokenAccess::Viewer
        );
        let seen = |target: &str, token: Option<&str>| Seen {
            target: target.to_owned(),
            token: token.map(|token| format!("Bearer {token}")),
        };
        assert_eq!(
            grafana.seen(),
            [
                seen("/api/health", None),
                seen("/api/datasources", Some(TOKEN)),
                seen("/api/access-control/user/permissions", Some(TOKEN)),
            ]
        );
    }

    #[tokio::test]
    async fn the_access_of_a_token_is_read_where_grafana_tells_it() {
        for (answer, expected) in [
            (
                (200, r#"{"dashboards:write":["dashboards:*"]}"#),
                database::types::data_sources::DataSourceTokenAccess::Elevated,
            ),
            ((404, "{}"), database::types::data_sources::DataSourceTokenAccess::Unknown),
        ] {
            let grafana = FakeGrafana::answering(move |target| {
                if target.contains("permissions") {
                    (answer.0, answer.1.to_owned())
                } else {
                    healthy(target)
                }
            })
            .await;
            assert_eq!(inspect(&grafana.url).await.unwrap().token_access, expected);
        }
    }

    #[tokio::test]
    async fn each_failure_is_told_apart_and_none_holds_the_token() {
        let failing = |on: &'static str, status: u16, body: &'static str| {
            move |target: &str| {
                if target == on { (status, body.to_owned()) } else { healthy(target) }
            }
        };
        let echo = "glsa_notARealTokenButLongEnough_0a1b2c3d";
        let cases = [
            (failing("/api/health", 302, ""), features::data_sources::Failure::Redirected, 0),
            (failing("/api/health", 404, echo), features::data_sources::Failure::NotGrafana, 0),
            (failing("/api/health", 200, "<html>"), features::data_sources::Failure::NotGrafana, 0),
            (
                failing("/api/health", 503, echo),
                features::data_sources::Failure::Unreachable {
                    reason: "it answered 503 Service Unavailable".to_owned(),
                },
                0,
            ),
            (
                failing("/api/datasources", 401, echo),
                features::data_sources::Failure::TokenRefused,
                1,
            ),
            (
                failing("/api/datasources", 403, echo),
                features::data_sources::Failure::TokenRefused,
                1,
            ),
            (failing("/api/datasources", 302, ""), features::data_sources::Failure::Redirected, 1),
            (
                failing("/api/datasources", 200, "[]"),
                features::data_sources::Failure::NoUsableFeed,
                1,
            ),
            (
                failing("/api/datasources", 200, r#""glsa_notARealTokenButLongEnough_0a1b2c3d""#),
                features::data_sources::Failure::NotGrafana,
                1,
            ),
        ];
        for (answer, expected, with_token) in cases {
            let grafana = FakeGrafana::answering(answer).await;
            let failure = inspect(&grafana.url).await.unwrap_err();
            assert_eq!(failure, expected);
            assert!(!format!("{failure} {failure:?}").contains(TOKEN));
            let seen = grafana.seen();
            assert!(!seen.iter().any(|request| request.target == "/login"), "{seen:?}");
            let sent = seen.iter().filter(|request| request.token.is_some()).count();
            assert_eq!(sent, with_token, "{expected:?}");
        }

        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let failure = inspect(&url).await.unwrap_err();
        assert!(matches!(failure, features::data_sources::Failure::Unreachable { .. }));
    }

    #[tokio::test]
    async fn an_answer_is_bounded() {
        let grafana = FakeGrafana::answering(|target| match target {
            "/api/datasources" => (200, " ".repeat(super::CHECK_LIMITS.response_bytes_max + 1)),
            _ => healthy(target),
        })
        .await;
        let failure = inspect(&grafana.url).await.unwrap_err();
        let features::data_sources::Failure::Unreachable { reason } = failure else {
            panic!("expected an unreachable Grafana, got {failure:?}");
        };
        assert!(reason.contains("exceeded"), "{reason}");

        let listed = serde_json::json!({"uid": "a", "type": "loki"});
        let listed = vec![listed; sentinel::sources::DATASOURCES_MAX + 1];
        let listed = serde_json::to_string(&listed).unwrap();
        let grafana = FakeGrafana::answering(move |target| match target {
            "/api/datasources" => (200, listed.clone()),
            _ => healthy(target),
        })
        .await;
        let failure = inspect(&grafana.url).await.unwrap_err();
        let features::data_sources::Failure::Unreachable { reason } = failure else {
            panic!("expected an unreachable Grafana, got {failure:?}");
        };
        assert!(reason.contains("datasources"), "{reason}");
    }

    #[tokio::test]
    async fn plain_http_to_a_public_address_is_refused_before_it_connects() {
        for host in ["93.184.216.34", "169.254.169.254", "[2606:2800:220:1::1]"] {
            let failure = inspect(&format!("http://{host}")).await.unwrap_err();
            let features::data_sources::Failure::Unreachable { reason } = failure else {
                panic!("expected an unreachable Grafana, got {failure:?}");
            };
            assert!(reason.contains("plain http is only for a private"), "{host}: {reason}");
        }
    }

    #[tokio::test]
    async fn labels_are_read_through_the_feed_they_are_asked_of() {
        let grafana = FakeGrafana::answering(|target| {
            let body = if target.contains("/search/tag/") {
                r#"{"tagValues":[{"type":"string","value":"elo"}]}"#
            } else if target.contains("/label/service_name/") {
                r#"{"status":"success","data":["elo","elo.api"]}"#
            } else if target.contains("/label/namespace/") {
                r#"{"status":"success"}"#
            } else {
                r#"{"status":"success","data":["prod"]}"#
            };
            (200, body.to_owned())
        })
        .await;
        let token = features::data_sources::Token::parse(TOKEN).unwrap();
        let base_url = features::data_sources::parse_base_url(&grafana.url).unwrap();
        let target = features::data_sources::Target { base_url: &base_url, token: &token };
        let connector = connector();
        let ask = async |uid: &str, feed_type, label| {
            let uid = uid.parse().unwrap();
            let query = features::data_sources::LabelQuery { uid: &uid, feed_type, label };
            connector.label_values(target, query).await.unwrap()
        };
        let services = features::data_sources::Label::Services;
        let loki = database::types::data_sources::DataSourceFeedType::Loki;
        let tempo = database::types::data_sources::DataSourceFeedType::Tempo;
        let prometheus = database::types::data_sources::DataSourceFeedType::Prometheus;
        let names = ["elo".parse().unwrap(), "elo.api".parse().unwrap()];
        let namespaces = features::data_sources::Label::NamespacesOf(&names);

        assert_eq!(ask("tempo", tempo, services).await, ["elo"]);
        assert_eq!(ask("loki", loki, services).await, ["elo", "elo.api"]);
        assert_eq!(ask("loki", loki, namespaces).await, ["prod"]);
        assert_eq!(ask("mimir", prometheus, namespaces).await, ["prod"]);

        let selector = "%7Bservice_name%3D~%22elo%7Celo%5C%5C.api%22%7D";
        let targets: Vec<String> = grafana.seen().into_iter().map(|seen| seen.target).collect();
        let proxied = |rest: String| format!("/api/datasources/proxy/uid/{rest}");
        assert_eq!(
            targets,
            [
                proxied("tempo/api/v2/search/tag/resource.service.name/values".to_owned()),
                proxied("loki/loki/api/v1/label/service_name/values".to_owned()),
                proxied(format!("loki/loki/api/v1/label/namespace/values?query={selector}")),
                proxied(format!(
                    "loki/loki/api/v1/label/k8s_namespace_name/values?query={selector}"
                )),
                proxied(format!("mimir/api/v1/label/namespace/values?match%5B%5D={selector}")),
                proxied(format!(
                    "mimir/api/v1/label/k8s_namespace_name/values?match%5B%5D={selector}"
                )),
            ]
        );
    }
}
