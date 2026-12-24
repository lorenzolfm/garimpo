pub const FIXTURES_BYTES_MAX: usize = 262_144;
pub const CASES_MAX: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixtures {
    schema: String,
    cases: Vec<Case>,
}

impl Fixtures {
    #[must_use]
    pub fn schema(&self) -> &str {
        &self.schema
    }

    #[must_use]
    pub fn cases(&self) -> &[Case] {
        &self.cases
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    pub query: String,
    pub when: String,
    pub given: Given,
    pub fires: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Given {
    Rows(String),
    Answer(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid(String);

impl std::fmt::Display for Invalid {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Invalid {}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFixtures {
    project: String,
    #[serde(default)]
    schema: String,
    #[serde(default)]
    case: Vec<RawCase>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCase {
    query: String,
    when: String,
    rows: Option<String>,
    answer: Option<String>,
    fires: bool,
}

fn case(config: &crate::config::Config, raw: RawCase) -> Result<Case, String> {
    let RawCase { query, when, rows, answer, fires } = raw;
    let Some(saved) = config.query(&query) else {
        return Err(format!("no saved query is named {query:?}"));
    };
    let given = match (saved.ask(), rows, answer) {
        (crate::config::Ask::Sql { .. }, Some(rows), None) => Given::Rows(rows),
        (
            crate::config::Ask::Promql { .. } | crate::config::Ask::Logql { .. },
            None,
            Some(answer),
        ) => Given::Answer(answer),
        (crate::config::Ask::Sql { .. }, _, _) => {
            return Err(format!("{query:?} is SQL, so its case {when:?} needs rows"));
        },
        _ => return Err(format!("{query:?} reads Grafana, so its case {when:?} needs answer")),
    };
    Ok(Case { query, when, given, fires })
}

pub fn parse(config: &crate::config::Config, input: &str) -> Result<Fixtures, Vec<Invalid>> {
    if input.len() > FIXTURES_BYTES_MAX {
        return Err(vec![Invalid(format!("more than {FIXTURES_BYTES_MAX} bytes"))]);
    }
    let raw: RawFixtures = toml::from_str(input)
        .map_err(|error| vec![Invalid(format!("invalid TOML: {}", error.message()))])?;
    let mut errors = Vec::new();
    if raw.project != config.project() {
        errors.push(Invalid(format!("project must be {:?}", config.project())));
    }
    if raw.case.len() > CASES_MAX {
        errors.push(Invalid(format!("more than {CASES_MAX} cases")));
    }
    let mut cases = Vec::new();
    for raw in raw.case.into_iter().take(CASES_MAX) {
        match case(config, raw) {
            Ok(case) => cases.push(case),
            Err(reason) => errors.push(Invalid(reason)),
        }
    }
    for query in config.queries() {
        let name = query.name().as_str();
        for (fires, what) in [(true, "fires"), (false, "stays quiet")] {
            if !cases.iter().any(|case| case.query == name && case.fires == fires) {
                errors.push(Invalid(format!("{name:?} has no case where it {what}")));
            }
        }
    }
    if errors.is_empty() { Ok(Fixtures { schema: raw.schema, cases }) } else { Err(errors) }
}

pub fn answer_fires(query: &crate::config::SavedQuery, answer: &str) -> Result<bool, Invalid> {
    let unreadable = |error: sentinel::sources::SourceError| {
        Invalid(format!("the recorded answer can't be read: {error}"))
    };
    match query.ask() {
        crate::config::Ask::Sql { .. } => Err(Invalid("SQL runs against rows".to_owned())),
        crate::config::Ask::Promql { .. } => {
            let series = sentinel::sources::parse_matrix(answer.as_bytes()).map_err(unreadable)?;
            let latest = series.iter().map(|series| {
                let values = series.points.iter().rev().map(|(_, value)| *value);
                values.into_iter().find(|value| value.is_finite())
            });
            Ok(!crate::answer::breaching_series(latest, query.threshold()).is_empty())
        },
        crate::config::Ask::Logql { .. } => {
            let lines =
                sentinel::sources::parse_stream_lines(answer.as_bytes()).map_err(unreadable)?;
            let count = u16::try_from(lines.len()).unwrap_or(u16::MAX);
            Ok(crate::answer::breaching_lines(count, query.threshold()))
        },
    }
}
