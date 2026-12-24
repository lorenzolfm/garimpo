mod lex;
mod logql;
mod promql;
mod traceql;

pub const QUERY_BYTES_MAX: usize = 4_096;
pub const SCOPED_BYTES_MAX: usize = 64 * 1024;
pub const DEPTH_MAX: usize = 32;

const _: () = assert!(QUERY_BYTES_MAX < SCOPED_BYTES_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(String);

impl Refused {
    fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

macro_rules! scoped_text {
    ($($name:ident),+ $(,)?) => {
        $(
            #[derive(Debug, Clone, PartialEq, Eq)]
            pub struct $name(String);

            impl $name {
                fn new(text: String) -> Result<Self, Refused> {
                    if text.len() > SCOPED_BYTES_MAX {
                        return Err(Refused::new(format!(
                            "the query is over {SCOPED_BYTES_MAX} bytes once it is scoped"
                        )));
                    }
                    Ok(Self(text))
                }

                #[must_use]
                pub fn as_str(&self) -> &str {
                    &self.0
                }
            }
        )+
    };
}

scoped_text!(ScopedPromql, ScopedLogql, ScopedTraceql);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MatchOp {
    Equal,
    NotEqual,
    Regex,
    NotRegex,
}

impl MatchOp {
    const fn symbol(self) -> &'static str {
        match self {
            Self::Equal => "=",
            Self::NotEqual => "!=",
            Self::Regex => "=~",
            Self::NotRegex => "!~",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Matcher {
    label: String,
    op: MatchOp,
    value: String,
}

impl Matcher {
    fn new(label: &str, op: MatchOp, value: String) -> Self {
        Self { label: label.to_owned(), op, value }
    }
}

impl std::fmt::Display for Matcher {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = crate::scope::lex::quote(&self.value);
        write!(formatter, "{}{}{value}", self.label, self.op.symbol())
    }
}

fn join<T: std::fmt::Display>(items: impl IntoIterator<Item = T>, separator: &str) -> String {
    items.into_iter().map(|item| item.to_string()).collect::<Vec<_>>().join(separator)
}

const CONDITIONS: [&str; 16] = [
    "code",
    "condition",
    "detected_level",
    "error",
    "health_status",
    "le",
    "level",
    "outcome",
    "phase",
    "quantile",
    "reason",
    "result",
    "severity",
    "status",
    "status_code",
    "sync_status",
];

fn without_conditions(matchers: &[Matcher]) -> Vec<&Matcher> {
    matchers.iter().filter(|matcher| !CONDITIONS.contains(&matcher.label.as_str())).collect()
}

pub fn promql_reports(query: &str) -> Result<Option<String>, Refused> {
    crate::scope::promql::reports(query)
}

pub fn promql_lookback(query: &str) -> Result<std::time::Duration, Refused> {
    crate::scope::promql::lookback(query)
}

pub fn logql_reports(query: &str) -> Result<Option<String>, Refused> {
    crate::scope::logql::reports(query)
}

#[must_use]
pub fn logql_lookback(query: &str) -> std::time::Duration {
    crate::scope::logql::lookback(query)
}

#[must_use]
pub fn traceql_reports(query: &str) -> Option<String> {
    crate::scope::traceql::reports(query)
}

fn any_of<'a>(literals: impl IntoIterator<Item = &'a str>) -> String {
    join(literals.into_iter().map(escape_regex), "|")
}

#[must_use]
pub fn escape_regex(literal: &str) -> String {
    let mut escaped = String::with_capacity(literal.len());
    for character in literal.chars() {
        if character.is_ascii_punctuation() && !matches!(character, '_' | '-' | '/') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn named<'a>(services: &[&'a str]) -> Result<Vec<&'a str>, Refused> {
    if services.is_empty() || services.iter().any(|service| service.is_empty()) {
        return Err(Refused::new("the project has no mapped service"));
    }
    Ok(services.to_vec())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricsScope {
    matcher: Matcher,
}

impl MetricsScope {
    pub fn new(services: &[&str], groups: &[&str]) -> Result<Self, Refused> {
        let services = named(services)?;
        let names = any_of(services.iter().copied());
        let prefixes: std::collections::BTreeSet<&str> = services
            .into_iter()
            .chain(groups.iter().copied())
            .filter(|name| !name.is_empty())
            .collect();
        let pattern = format!("(?:(?:{})/)?(?:{names})", any_of(prefixes));
        Ok(Self { matcher: Matcher::new("job", MatchOp::Regex, pattern) })
    }

    pub fn scope(&self, query: &str, window_seconds: u32) -> Result<ScopedPromql, Refused> {
        ScopedPromql::new(crate::scope::promql::scope(query, &self.matcher, window_seconds)?)
    }

    pub fn everything(&self) -> Result<ScopedPromql, Refused> {
        ScopedPromql::new(format!("{{{}}}", self.matcher))
    }

    pub fn metrics_named(&self, names: &[String]) -> Result<ScopedPromql, Refused> {
        let pattern = any_of(names.iter().map(String::as_str));
        let names = Matcher::new("__name__", MatchOp::Regex, pattern);
        ScopedPromql::new(format!("{{{}, {names}}}", self.matcher))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogScope {
    matchers: Vec<Matcher>,
}

impl LogScope {
    pub fn new(namespace: &str, services: &[&str]) -> Result<Self, Refused> {
        let services = named(services)?;
        Ok(Self {
            matchers: vec![
                Matcher::new("namespace", MatchOp::Equal, namespace.to_owned()),
                Matcher::new("service_name", MatchOp::Regex, any_of(services)),
            ],
        })
    }

    pub fn from_selector(selector: &str) -> Result<Self, Refused> {
        let matchers = crate::scope::logql::selector(selector)?;
        let narrows = |matcher: &Matcher| {
            matches!(matcher.op, MatchOp::Equal | MatchOp::Regex) && !matcher.value.is_empty()
        };
        if !matchers.iter().any(narrows) {
            return Err(Refused::new("the project's loki_selector selects no stream by name"));
        }
        Ok(Self { matchers })
    }

    fn selector(&self) -> String {
        format!("{{{}}}", join(&self.matchers, ", "))
    }

    pub fn everything(&self) -> Result<ScopedLogql, Refused> {
        ScopedLogql::new(self.selector())
    }

    #[must_use]
    pub fn pipeline_of<'a>(&self, query: &'a str) -> &'a str {
        let query = query.trim();
        query.strip_prefix(self.selector().as_str()).map_or(query, str::trim_start)
    }

    pub fn scope(&self, pipeline: &str) -> Result<ScopedLogql, Refused> {
        let stages = crate::scope::logql::pipeline(pipeline)?;
        let selector = self.selector();
        ScopedLogql::new(if stages.is_empty() { selector } else { format!("{selector} {stages}") })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceScope {
    services: Vec<String>,
}

impl TraceScope {
    pub fn new(services: &[&str]) -> Result<Self, Refused> {
        let services = named(services)?.into_iter().map(str::to_owned).collect();
        Ok(Self { services })
    }

    #[must_use]
    pub fn holds(&self, service: &str) -> bool {
        self.services.iter().any(|held| held == service)
    }

    fn services_filter(&self) -> String {
        let services = self.services.iter().map(|service| {
            format!("{} = {}", crate::scope::traceql::SERVICE, crate::scope::lex::quote(service))
        });
        format!("( {} )", join(services, " || "))
    }

    #[must_use]
    pub fn filter_of<'a>(&self, query: &'a str) -> &'a str {
        let query = query.trim();
        let select = format!("| select({})", crate::scope::traceql::SELECTED);
        let spans = query.strip_suffix(select.as_str()).unwrap_or(query).trim_end();
        let scope = self.services_filter();
        if spans == format!("{{ {scope} }}") {
            return "";
        }
        spans
            .strip_prefix(format!("{{ {scope} && ( ").as_str())
            .and_then(|rest| rest.strip_suffix(" ) }"))
            .unwrap_or(query)
    }

    pub fn scope(&self, filter: &str) -> Result<ScopedTraceql, Refused> {
        let filter = crate::scope::traceql::filter(filter)?;
        let scope = self.services_filter();
        let spans = if filter.is_empty() {
            format!("{{ {scope} }}")
        } else {
            format!("{{ {scope} && ( {filter} ) }}")
        };
        ScopedTraceql::new(format!("{spans} | select({})", crate::scope::traceql::SELECTED))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_scoped_query_is_scoped_again_to_the_same_streams_and_spans() {
        let logs = super::LogScope::new("shop", &["api", "web"]).unwrap();
        for pipeline in ["", "|= \"panic\"", "| json | level = \"error\""] {
            let scoped = logs.scope(pipeline).unwrap();
            let again = logs.scope(logs.pipeline_of(scoped.as_str())).unwrap();
            assert_eq!(scoped, again);
        }
        assert_eq!(logs.pipeline_of(" |= \"panic\" "), "|= \"panic\"");
        assert!(logs.scope(logs.pipeline_of("{namespace=\"other\"} |= \"panic\"")).is_err());

        let traces = super::TraceScope::new(&["api", "web"]).unwrap();
        for filter in ["", "status = error", "( status = error ) || ( duration > 1s )"] {
            let scoped = traces.scope(filter).unwrap();
            let again = traces.scope(traces.filter_of(scoped.as_str())).unwrap();
            assert_eq!(scoped, again);
        }
        assert_eq!(traces.filter_of("status = error"), "status = error");
        let other = super::TraceScope::new(&["other"]).unwrap().scope("status = error").unwrap();
        assert!(traces.scope(traces.filter_of(other.as_str())).is_err());
    }

    #[test]
    fn a_scoped_promql_is_scoped_again() {
        let metrics = super::MetricsScope::new(&["api"], &["shop"]).unwrap();
        for query in [
            "sum(rate(http_requests_total{code=~\"5..\"}[5m]))",
            "max_over_time(up[1h:5m] offset 1h)",
            "sum by (pod) (a) / on (pod) group_left (node) b",
        ] {
            let scoped = metrics.scope(query, 604_800).unwrap();
            assert_eq!(metrics.scope(scoped.as_str(), 604_800).unwrap(), scoped);
        }
    }
}
