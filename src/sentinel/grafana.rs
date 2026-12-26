pub const ACCEPT: &str = "application/json";

const HEALTH: &str = "/api/health";
const DATASOURCES: &str = "/api/datasources";
const PERMISSIONS: &str = "/api/access-control/user/permissions";
const ALERTS: &str =
    "/api/alertmanager/grafana/api/v2/alerts?active=true&silenced=false&inhibited=false";

#[derive(Debug)]
pub enum Error {
    Http(crate::sentinel::http::Error),
    Source(sentinel::sources::SourceError),
    Time(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(error) => write!(formatter, "grafana: {error}"),
            Self::Source(error) => write!(formatter, "grafana: {error}"),
            Self::Time(error) => write!(formatter, "grafana: time: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::sentinel::http::Error> for Error {
    fn from(error: crate::sentinel::http::Error) -> Self {
        Self::Http(error)
    }
}

impl From<sentinel::sources::SourceError> for Error {
    fn from(error: sentinel::sources::SourceError) -> Self {
        Self::Source(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub start: time::OffsetDateTime,
    pub end: time::OffsetDateTime,
}

impl Range {
    fn rfc3339(self) -> Result<(String, String), Error> {
        Ok((rfc3339(self.start)?, rfc3339(self.end)?))
    }
}

#[derive(Debug, Clone)]
pub struct Grafana {
    client: crate::sentinel::http::Client,
}

fn rfc3339(at: time::OffsetDateTime) -> Result<String, Error> {
    at.format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| Error::Time(error.to_string()))
}

fn proxy(uid: &sentinel::config::DatasourceUid, rest: &str) -> String {
    format!("/api/datasources/proxy/uid/{}{rest}", uid.as_str())
}

impl Grafana {
    #[must_use]
    pub const fn new(client: crate::sentinel::http::Client) -> Self {
        Self { client }
    }

    #[must_use]
    pub fn redact(&self, text: &str) -> String {
        self.client.redact(text)
    }

    pub async fn health(&self) -> Result<String, Error> {
        let response = self.client.get_without_token(HEALTH).await?;
        Ok(sentinel::sources::parse_grafana_health(&response.body)?)
    }

    pub async fn datasources(&self) -> Result<Vec<sentinel::sources::Datasource>, Error> {
        let response = self.client.get(DATASOURCES).await?;
        Ok(sentinel::sources::parse_datasources(&response.body)?)
    }

    pub async fn token_reach(&self) -> Result<sentinel::sources::TokenReach, Error> {
        let response = self.client.get(PERMISSIONS).await?;
        Ok(sentinel::sources::parse_token_reach(&response.body)?)
    }

    pub async fn prometheus_label_values(
        &self,
        uid: &sentinel::config::DatasourceUid,
        label: &str,
        selector: Option<&str>,
    ) -> Result<Vec<String>, Error> {
        let query = selector.map_or_else(String::new, |selector| {
            format!("?{}", crate::sentinel::http::query(&[("match[]", selector)]))
        });
        let path = proxy(uid, &format!("/api/v1/label/{label}/values{query}"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_label_values(&response.body)?)
    }

    pub async fn loki_label_values(
        &self,
        uid: &sentinel::config::DatasourceUid,
        label: &str,
        selector: Option<&str>,
    ) -> Result<Vec<String>, Error> {
        let query = selector.map_or_else(String::new, |selector| {
            format!("?{}", crate::sentinel::http::query(&[("query", selector)]))
        });
        let path = proxy(uid, &format!("/loki/api/v1/label/{label}/values{query}"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_label_values(&response.body)?)
    }

    pub async fn tempo_tag_values(
        &self,
        uid: &sentinel::config::DatasourceUid,
        tag: &str,
    ) -> Result<Vec<String>, Error> {
        let path = proxy(uid, &format!("/api/v2/search/tag/{tag}/values"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_tempo_tag_values(&response.body)?)
    }

    pub async fn prometheus_instant(
        &self,
        uid: &sentinel::config::DatasourceUid,
        promql: &str,
        at: time::OffsetDateTime,
    ) -> Result<Vec<sentinel::sources::Sample>, Error> {
        let when = rfc3339(at)?;
        let query = crate::sentinel::http::query(&[("query", promql), ("time", &when)]);
        let response = self.client.get(&format!("{}?{query}", proxy(uid, "/api/v1/query"))).await?;
        Ok(sentinel::sources::parse_vector(&response.body)?)
    }

    pub async fn loki_instant(
        &self,
        uid: &sentinel::config::DatasourceUid,
        logql: &str,
        at: time::OffsetDateTime,
    ) -> Result<Vec<sentinel::sources::Sample>, Error> {
        let when = rfc3339(at)?;
        let query = crate::sentinel::http::query(&[("query", logql), ("time", &when)]);
        let path = format!("{}?{query}", proxy(uid, "/loki/api/v1/query"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_vector(&response.body)?)
    }

    pub async fn loki_lines(
        &self,
        uid: &sentinel::config::DatasourceUid,
        logql: &str,
        start: time::OffsetDateTime,
        end: time::OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<sentinel::sources::LogLine>, Error> {
        let (from, to, limit) = (rfc3339(start)?, rfc3339(end)?, limit.to_string());
        let query = crate::sentinel::http::query(&[
            ("query", logql),
            ("start", &from),
            ("end", &to),
            ("limit", &limit),
            ("direction", "backward"),
        ]);
        let path = format!("{}?{query}", proxy(uid, "/loki/api/v1/query_range"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_streams(&response.body)?)
    }

    pub async fn alerts(&self) -> Result<Vec<sentinel::sources::Alert>, Error> {
        let response = self.client.get(ALERTS).await?;
        Ok(sentinel::sources::parse_alerts(&response.body)?)
    }

    pub async fn tempo_search(
        &self,
        uid: &sentinel::config::DatasourceUid,
        traceql: &str,
        start: time::OffsetDateTime,
        end: time::OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<sentinel::sources::TraceSummary>, Error> {
        let start_epoch = start.unix_timestamp().to_string();
        let end_epoch = end.unix_timestamp().to_string();
        let limit_text = limit.to_string();
        let query = crate::sentinel::http::query(&[
            ("q", traceql),
            ("start", &start_epoch),
            ("end", &end_epoch),
            ("limit", &limit_text),
        ]);
        let path = format!("{}?{query}", proxy(uid, "/api/search"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_tempo_search(&response.body)?)
    }

    pub async fn metric_names(
        &self,
        uid: &sentinel::config::DatasourceUid,
        scoped: &sentinel::scope::ScopedPromql,
        range: Range,
    ) -> Result<Vec<String>, Error> {
        let (start, end) = range.rfc3339()?;
        let query = crate::sentinel::http::query(&[
            ("match[]", scoped.as_str()),
            ("start", &start),
            ("end", &end),
        ]);
        let path = proxy(uid, &format!("/api/v1/label/__name__/values?{query}"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_label_values(&response.body)?)
    }

    pub async fn metric_series(
        &self,
        uid: &sentinel::config::DatasourceUid,
        scoped: &sentinel::scope::ScopedPromql,
        range: Range,
        limit: u32,
    ) -> Result<Vec<sentinel::sources::Labels>, Error> {
        let (start, end) = range.rfc3339()?;
        let query = crate::sentinel::http::query(&[
            ("match[]", scoped.as_str()),
            ("start", &start),
            ("end", &end),
            ("limit", &limit.to_string()),
        ]);
        let response = self.client.get(&proxy(uid, &format!("/api/v1/series?{query}"))).await?;
        Ok(sentinel::sources::parse_series_labels(&response.body)?)
    }

    pub async fn metric_types(
        &self,
        uid: &sentinel::config::DatasourceUid,
    ) -> Result<std::collections::BTreeMap<String, String>, Error> {
        let path = proxy(uid, "/api/v1/metadata?limit_per_metric=1");
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_metric_types(&response.body)?)
    }

    pub async fn metrics_range(
        &self,
        uid: &sentinel::config::DatasourceUid,
        scoped: &sentinel::scope::ScopedPromql,
        range: Range,
        step: std::num::NonZeroU32,
        limit: u32,
    ) -> Result<Vec<sentinel::sources::Series>, Error> {
        self.prometheus_range(uid, scoped.as_str(), range, step, limit).await
    }

    pub async fn prometheus_range(
        &self,
        uid: &sentinel::config::DatasourceUid,
        promql: &str,
        range: Range,
        step: std::num::NonZeroU32,
        limit: u32,
    ) -> Result<Vec<sentinel::sources::Series>, Error> {
        let (start, end) = range.rfc3339()?;
        let query = crate::sentinel::http::query(&[
            ("query", promql),
            ("start", &start),
            ("end", &end),
            ("step", &step.to_string()),
            ("limit", &limit.to_string()),
        ]);
        let path = proxy(uid, &format!("/api/v1/query_range?{query}"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_matrix(&response.body)?)
    }

    pub async fn log_streams(
        &self,
        uid: &sentinel::config::DatasourceUid,
        scoped: &sentinel::scope::ScopedLogql,
        range: Range,
    ) -> Result<Vec<sentinel::sources::Labels>, Error> {
        let (start, end) = range.rfc3339()?;
        let query = crate::sentinel::http::query(&[
            ("match[]", scoped.as_str()),
            ("start", &start),
            ("end", &end),
        ]);
        let path = proxy(uid, &format!("/loki/api/v1/series?{query}"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_series_labels(&response.body)?)
    }

    pub async fn log_lines(
        &self,
        uid: &sentinel::config::DatasourceUid,
        scoped: &sentinel::scope::ScopedLogql,
        range: Range,
        limit: u32,
    ) -> Result<Vec<sentinel::sources::StreamLine>, Error> {
        let (start, end) = range.rfc3339()?;
        let query = crate::sentinel::http::query(&[
            ("query", scoped.as_str()),
            ("start", &start),
            ("end", &end),
            ("limit", &limit.to_string()),
            ("direction", "backward"),
        ]);
        let path = proxy(uid, &format!("/loki/api/v1/query_range?{query}"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_stream_lines(&response.body)?)
    }

    pub async fn log_counts(
        &self,
        uid: &sentinel::config::DatasourceUid,
        scoped: &sentinel::scope::ScopedLogql,
        range: Range,
        counted: std::time::Duration,
        step: std::num::NonZeroU32,
    ) -> Result<Vec<sentinel::sources::Series>, Error> {
        let (start, end) = range.rfc3339()?;
        let counts = format!("sum(count_over_time({} [{}s]))", scoped.as_str(), counted.as_secs());
        let query = crate::sentinel::http::query(&[
            ("query", &counts),
            ("start", &start),
            ("end", &end),
            ("step", &step.to_string()),
        ]);
        let path = proxy(uid, &format!("/loki/api/v1/query_range?{query}"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_matrix(&response.body)?)
    }

    pub async fn spans(
        &self,
        uid: &sentinel::config::DatasourceUid,
        scoped: &sentinel::scope::ScopedTraceql,
        range: Range,
        traces: u32,
        spans_per_trace: u32,
    ) -> Result<sentinel::sources::FoundSpans, Error> {
        let query = crate::sentinel::http::query(&[
            ("q", scoped.as_str()),
            ("start", &range.start.unix_timestamp().to_string()),
            ("end", &range.end.unix_timestamp().to_string()),
            ("limit", &traces.to_string()),
            ("spss", &spans_per_trace.to_string()),
        ]);
        let response = self.client.get(&proxy(uid, &format!("/api/search?{query}"))).await?;
        Ok(sentinel::sources::parse_spans(&response.body)?)
    }
}
