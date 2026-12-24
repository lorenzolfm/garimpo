pub const CONFIG_BYTES_MAX: usize = 262_144;
pub const PROSE_CHARS_MAX: usize = 1_024;
pub const TABLES_MAX: usize = 128;
pub const FUNCTIONS_MAX: usize = 16;
pub const COLUMNS_MAX: usize = 128;
pub const QUERIES_MAX: usize = 64;
pub const PATHS_MAX: usize = 64;
pub const PATH_BYTES_MAX: usize = 256;
pub const IDENTIFIER_BYTES_MAX: usize = 63;
pub const HOST_BYTES_MAX: usize = 253;
pub const SQL_BYTES_MAX: usize = 4_096;
pub const OWNER_BYTES_MAX: usize = 39;
pub const SLUG_BYTES_MAX: usize = 64;
pub const URL_BYTES_MAX: usize = 512;
pub const WINDOW_MINUTES_MAX: u32 = 7 * 24 * 60;
pub const LOG_LINES_COUNTED_MAX: u16 = 200;
pub const ROWS_MAX: u32 = 500;
pub const SECONDS_MAX: u32 = 30;
pub const COST_MAX: u32 = 100_000_000;
pub const READS_PER_DAY_MAX: u32 = 1_000;
pub const AUDITS_PER_DAY_MAX: u32 = 50;

const ROWS_DEFAULT: u32 = 100;
const SECONDS_DEFAULT: u32 = 5;
const COST_DEFAULT: u32 = 1_000_000;
const READS_PER_DAY_DEFAULT: u32 = 200;
const AUDITS_PER_DAY_DEFAULT: u32 = 10;
const WINDOW_MINUTES_DEFAULT: u32 = 60;
const PORT_DEFAULT: u16 = 5_432;
const DEFAULT_SCHEMA: &str = "public";

const _: () = assert!(ROWS_DEFAULT <= ROWS_MAX);
const _: () = assert!(SECONDS_DEFAULT <= SECONDS_MAX);
const _: () = assert!(COST_DEFAULT <= COST_MAX);
const _: () = assert!(READS_PER_DAY_DEFAULT <= READS_PER_DAY_MAX);
const _: () = assert!(AUDITS_PER_DAY_DEFAULT <= AUDITS_PER_DAY_MAX);
const _: () = assert!(WINDOW_MINUTES_DEFAULT <= WINDOW_MINUTES_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    errors: Vec<ValidationError>,
}

impl ParseError {
    #[must_use]
    pub fn errors(&self) -> &[ValidationError] {
        &self.errors
    }

    fn of(error: ValidationError) -> Self {
        Self { errors: vec![error] }
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, error) in self.errors.iter().enumerate() {
            if index > 0 {
                formatter.write_str("; ")?;
            }
            write!(formatter, "{error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    TooLarge { bytes: usize },
    Syntax { message: String },
    Invalid { path: String, reason: String },
    OutOfBounds { path: String, value: u32, max: u32 },
    Duplicate { path: String, value: String },
    TooMany { path: String, count: usize, max: usize },
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { bytes } => {
                write!(formatter, "{bytes} bytes, more than {CONFIG_BYTES_MAX}")
            },
            Self::Syntax { message } => write!(formatter, "invalid TOML: {message}"),
            Self::Invalid { path, reason } => write!(formatter, "{path}: {reason}"),
            Self::OutOfBounds { path, value, max } => {
                write!(formatter, "{path}: {value} is outside 1..={max}")
            },
            Self::Duplicate { path, value } => write!(formatter, "{path}: {value:?} is repeated"),
            Self::TooMany { path, count, max } => {
                write!(formatter, "{path}: {count} entries, more than {max}")
            },
        }
    }
}

impl std::error::Error for ValidationError {}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub(crate) project: String,
    pub(crate) reads: String,
    pub(crate) postgres: Option<Postgres>,
    pub(crate) github: Option<Github>,
    pub(crate) site: Option<Site>,
    pub(crate) queries: Vec<SavedQuery>,
}

impl Config {
    #[must_use]
    pub fn project(&self) -> &str {
        &self.project
    }

    #[must_use]
    pub fn reads(&self) -> &str {
        &self.reads
    }

    #[must_use]
    pub const fn postgres(&self) -> Option<&Postgres> {
        self.postgres.as_ref()
    }

    #[must_use]
    pub const fn github(&self) -> Option<&Github> {
        self.github.as_ref()
    }

    #[must_use]
    pub const fn site(&self) -> Option<&Site> {
        self.site.as_ref()
    }

    #[must_use]
    pub fn queries(&self) -> &[SavedQuery] {
        &self.queries
    }

    #[must_use]
    pub fn query(&self, name: &str) -> Option<&SavedQuery> {
        self.queries.iter().find(|query| query.name.as_str() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Postgres {
    host: String,
    port: u16,
    database: String,
    user: String,
    password_file: String,
    tables: Vec<Table>,
    functions: Vec<String>,
    budget: DatabaseBudget,
}

impl Postgres {
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }

    #[must_use]
    pub fn database(&self) -> &str {
        &self.database
    }

    #[must_use]
    pub fn user(&self) -> &str {
        &self.user
    }

    #[must_use]
    pub fn password_file(&self) -> &str {
        &self.password_file
    }

    #[must_use]
    pub fn tables(&self) -> &[Table] {
        &self.tables
    }

    #[must_use]
    pub fn functions(&self) -> &[String] {
        &self.functions
    }

    #[must_use]
    pub const fn budget(&self) -> DatabaseBudget {
        self.budget
    }

    fn table(&self, schema: &str, name: &str) -> Option<&Table> {
        self.tables.iter().find(|table| table.schema == schema && table.name == name)
    }

    #[must_use]
    pub fn may_read(&self, schema: &str, table: &str, column: &str) -> bool {
        self.table(schema, table).is_some_and(|table| table.columns.iter().any(|own| own == column))
    }

    #[must_use]
    pub fn shows(&self, schema: &str, table: &str, column: &str) -> bool {
        self.table(schema, table).is_some_and(|table| table.shown.iter().any(|own| own == column))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    schema: String,
    name: String,
    columns: Vec<String>,
    shown: Vec<String>,
}

impl Table {
    #[must_use]
    pub fn schema(&self) -> &str {
        &self.schema
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn columns(&self) -> &[String] {
        &self.columns
    }

    #[must_use]
    pub fn shown(&self) -> &[String] {
        &self.shown
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatabaseBudget {
    pub rows: u32,
    pub seconds: u32,
    pub cost: u32,
    pub reads_per_day: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GithubRead {
    Issues,
    PullRequests,
    Discussions,
    Releases,
    Files,
}

impl GithubRead {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Issues => "issues",
            Self::PullRequests => "pull_requests",
            Self::Discussions => "discussions",
            Self::Releases => "releases",
            Self::Files => "files",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Github {
    reads: std::collections::BTreeSet<GithubRead>,
    files: Vec<String>,
    reads_per_day: u32,
}

impl Github {
    #[must_use]
    pub fn may_read(&self, what: GithubRead) -> bool {
        self.reads.contains(&what)
    }

    pub fn reads(&self) -> impl Iterator<Item = GithubRead> + '_ {
        self.reads.iter().copied()
    }

    #[must_use]
    pub fn files(&self) -> &[String] {
        &self.files
    }

    #[must_use]
    pub const fn reads_per_day(&self) -> u32 {
        self.reads_per_day
    }

    #[must_use]
    pub fn allows_file(&self, path: &str) -> bool {
        self.may_read(GithubRead::Files)
            && check_file_path(path).is_ok()
            && self.files.iter().any(|allowed| {
                if allowed.ends_with('/') { path.starts_with(allowed) } else { path == allowed }
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pages {
    Every,
    Listed(Vec<String>),
}

impl Pages {
    fn allows(&self, bare: &str) -> bool {
        match self {
            Self::Every => true,
            Self::Listed(listed) => listed.iter().any(|allowed| {
                let is_folder = allowed.ends_with('/') && allowed != "/";
                bare == allowed || is_folder && bare.starts_with(allowed.as_str())
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    url: String,
    pages: Pages,
    reads_per_day: u32,
    audit: Option<Audit>,
}

impl Site {
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    #[must_use]
    pub const fn pages(&self) -> &Pages {
        &self.pages
    }

    #[must_use]
    pub const fn reads_per_day(&self) -> u32 {
        self.reads_per_day
    }

    #[must_use]
    pub const fn audit(&self) -> Option<&Audit> {
        self.audit.as_ref()
    }

    #[must_use]
    pub fn allows(&self, path: &str) -> bool {
        let bare = path.split_once('?').map_or(path, |(bare, _)| bare);
        check_url_path(path).is_ok() && self.pages.allows(bare)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audit {
    api_key_file: String,
    audits_per_day: u32,
}

impl Audit {
    #[must_use]
    pub fn api_key_file(&self) -> &str {
        &self.api_key_file
    }

    #[must_use]
    pub const fn audits_per_day(&self) -> u32 {
        self.audits_per_day
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threshold {
    pub comparison: sentinel::config::Comparison,
    pub value: f64,
}

impl Threshold {
    #[must_use]
    pub fn breaches(self, value: f64) -> bool {
        self.comparison.breaches(value, self.value)
    }
}

impl std::fmt::Display for Threshold {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} {}", self.comparison.as_str(), self.value)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedQuery {
    name: sentinel::config::ProbeName,
    owner: String,
    asks: String,
    ask: Ask,
    threshold: Threshold,
}

impl SavedQuery {
    #[must_use]
    pub const fn name(&self) -> &sentinel::config::ProbeName {
        &self.name
    }

    #[must_use]
    pub fn owner(&self) -> &str {
        &self.owner
    }

    #[must_use]
    pub fn asks(&self) -> &str {
        &self.asks
    }

    #[must_use]
    pub const fn ask(&self) -> &Ask {
        &self.ask
    }

    #[must_use]
    pub const fn threshold(&self) -> Threshold {
        self.threshold
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Sql { sql: String, value: String, shown: Vec<String> },
    Promql { query: String, window_minutes: u32 },
    Logql { pipeline: String, window_minutes: u32 },
}

impl Ask {
    #[must_use]
    pub const fn language(&self) -> &'static str {
        match self {
            Self::Sql { .. } => "sql",
            Self::Promql { .. } => "promql",
            Self::Logql { .. } => "logql",
        }
    }

    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Sql { sql, .. } => sql,
            Self::Promql { query, .. } => query,
            Self::Logql { pipeline, .. } => pipeline,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    project: String,
    reads: String,
    postgres: Option<RawPostgres>,
    github: Option<RawGithub>,
    site: Option<RawSite>,
    #[serde(default)]
    query: Vec<RawQuery>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPostgres {
    host: String,
    #[serde(default = "port_default")]
    port: u16,
    database: String,
    user: String,
    password_file: String,
    #[serde(default)]
    functions: Vec<String>,
    #[serde(default)]
    table: Vec<RawTable>,
    #[serde(default)]
    budget: RawDatabaseBudget,
}

const fn port_default() -> u16 {
    PORT_DEFAULT
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTable {
    name: String,
    columns: Vec<String>,
    #[serde(default)]
    shown: Vec<String>,
}

#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDatabaseBudget {
    rows: Option<u32>,
    seconds: Option<u32>,
    cost: Option<u32>,
    reads_per_day: Option<u32>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGithub {
    reads: Vec<GithubRead>,
    #[serde(default)]
    files: Vec<String>,
    reads_per_day: Option<u32>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSite {
    url: String,
    paths: Option<Vec<String>>,
    reads_per_day: Option<u32>,
    audit: Option<RawAudit>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAudit {
    api_key_file: String,
    audits_per_day: Option<u32>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawQuery {
    name: String,
    owner: String,
    asks: String,
    sql: Option<String>,
    promql: Option<String>,
    logql: Option<String>,
    value: Option<String>,
    #[serde(default)]
    shown: Vec<String>,
    window_minutes: Option<u32>,
    op: sentinel::config::Comparison,
    threshold: f64,
}

fn check_prose(text: &str) -> Result<(), String> {
    if text.trim().is_empty() || text.chars().count() > PROSE_CHARS_MAX {
        return Err(format!("must be 1..={PROSE_CHARS_MAX} characters"));
    }
    if text.chars().any(|found| found.is_control() && found != '\n') {
        return Err("must not contain control characters".to_owned());
    }
    Ok(())
}

fn check_slug(text: &str) -> Result<(), String> {
    let is_word = |word: &str| {
        !word.is_empty()
            && word.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    if text.len() > SLUG_BYTES_MAX || !text.split('-').all(is_word) {
        return Err("must be a project slug: lowercase words joined by '-'".to_owned());
    }
    Ok(())
}

fn check_identifier(text: &str) -> Result<(), String> {
    let starts = text.bytes().next().is_some_and(|byte| byte.is_ascii_lowercase() || byte == b'_');
    if !starts
        || text.len() > IDENTIFIER_BYTES_MAX
        || !text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err("must be a lowercase SQL identifier of 1..=63 bytes".to_owned());
    }
    Ok(())
}

fn check_host(text: &str) -> Result<(), String> {
    if text.is_empty()
        || text.len() > HOST_BYTES_MAX
        || !text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':'))
    {
        return Err("must be a host name or an IP address".to_owned());
    }
    Ok(())
}

fn check_owner(text: &str) -> Result<(), String> {
    if text.is_empty()
        || text.len() > OWNER_BYTES_MAX
        || !text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err("must be a GitHub login".to_owned());
    }
    Ok(())
}

fn check_secret_file(path: &str) -> Result<(), String> {
    if !path.starts_with('/') || path.split('/').any(|part| part == "..") {
        return Err("must be the absolute path of a file that holds the secret".to_owned());
    }
    Ok(())
}

fn check_segments(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > PATH_BYTES_MAX {
        return Err(format!("must be 1..={PATH_BYTES_MAX} bytes"));
    }
    if path.split('/').any(|segment| matches!(segment, "." | "..")) {
        return Err("must not contain '.' or '..' segments".to_owned());
    }
    Ok(())
}

pub fn check_file_path(path: &str) -> Result<(), String> {
    check_segments(path)?;
    if path.starts_with('/')
        || path.contains("//")
        || !path
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-'))
    {
        return Err("must be a path inside the repository".to_owned());
    }
    Ok(())
}

pub fn check_url_path(path: &str) -> Result<(), String> {
    let bare = path.split_once('?').map_or(path, |(bare, _)| bare);
    check_segments(bare)?;
    let encoded = bare.to_ascii_lowercase();
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.len() > PATH_BYTES_MAX
        || encoded.contains("%2e")
        || encoded.contains("%2f")
        || path.contains(['#', '\\'])
        || !path.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err("must be a path of the site, starting with one '/'".to_owned());
    }
    Ok(())
}

fn check_site_url(url: &str) -> Result<(), String> {
    let loopback = ["http://127.0.0.1", "http://localhost"].iter().any(|allowed| {
        url.strip_prefix(allowed).is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
    });
    let host = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let Some(host) = host.filter(|host| !host.is_empty() && url.len() <= URL_BYTES_MAX) else {
        return Err("must be the site's https:// address".to_owned());
    };
    if !url.starts_with("https://") && !loopback {
        return Err("must use https".to_owned());
    }
    let (name, port) = host.split_once(':').map_or((host, None), |(name, port)| (name, Some(port)));
    if port.is_some_and(|port| port.parse::<std::num::NonZeroU16>().is_err()) {
        return Err("must have a port in 1..=65535, or none".to_owned());
    }
    check_host(name).map_err(|_| "must be a scheme and a host, without a path".to_owned())
}

fn check_promql(query: &str, window_minutes: u32) -> Result<(), String> {
    sentinel::scope::MetricsScope::new(&["any"], &[])
        .and_then(|scope| scope.scope(query, window_minutes.saturating_mul(60)))
        .map(|_| ())
        .map_err(|refused| refused.to_string())
}

fn check_logql(pipeline: &str) -> Result<(), String> {
    sentinel::scope::LogScope::new("any", &["any"])
        .and_then(|scope| scope.scope(pipeline))
        .map(|_| ())
        .map_err(|refused| refused.to_string())
}

fn check_sql(sql: &str) -> Result<(), String> {
    if sql.trim().is_empty() || sql.len() > SQL_BYTES_MAX || sql.contains('\0') {
        return Err(format!("must be 1..={SQL_BYTES_MAX} bytes"));
    }
    Ok(())
}

#[derive(Default)]
struct Errors {
    list: Vec<ValidationError>,
}

impl Errors {
    fn check(&mut self, path: &str, checked: Result<(), String>) {
        if let Err(reason) = checked {
            self.list.push(ValidationError::Invalid { path: path.to_owned(), reason });
        }
    }

    fn bounded(&mut self, path: &str, given: Option<u32>, default: u32, max: u32) -> u32 {
        let value = given.unwrap_or(default);
        if !(1..=max).contains(&value) {
            self.list.push(ValidationError::OutOfBounds { path: path.to_owned(), value, max });
        }
        value
    }

    fn at_most(&mut self, path: &str, count: usize, max: usize) {
        if count > max {
            self.list.push(ValidationError::TooMany { path: path.to_owned(), count, max });
        }
    }

    fn unique<'a>(&mut self, path: &str, values: impl IntoIterator<Item = &'a str>) {
        let mut seen = std::collections::BTreeSet::new();
        for value in values {
            if !seen.insert(value) {
                self.list.push(ValidationError::Duplicate {
                    path: path.to_owned(),
                    value: value.to_owned(),
                });
            }
        }
    }

    fn table(&mut self, path: &str, raw: RawTable) -> Table {
        let (schema, name) = match raw.name.split_once('.') {
            Some((schema, name)) => (schema.to_owned(), name.to_owned()),
            None => (DEFAULT_SCHEMA.to_owned(), raw.name),
        };
        self.check(&format!("{path}.name"), check_identifier(&schema));
        self.check(&format!("{path}.name"), check_identifier(&name));
        if matches!(schema.as_str(), "pg_catalog" | "information_schema" | "pg_toast") {
            self.check(&format!("{path}.name"), Err("must not be a system schema".to_owned()));
        }
        let columns_path = format!("{path}.columns");
        if raw.columns.is_empty() {
            self.check(&columns_path, Err("must name each column that may be read".to_owned()));
        }
        self.at_most(&columns_path, raw.columns.len(), COLUMNS_MAX);
        self.unique(&columns_path, raw.columns.iter().map(String::as_str));
        for column in &raw.columns {
            self.check(&columns_path, check_identifier(column));
        }
        for column in &raw.shown {
            if !raw.columns.contains(column) {
                self.check(
                    &format!("{path}.shown"),
                    Err(format!("{column:?} is not one of the columns")),
                );
            }
        }
        Table { schema, name, columns: raw.columns, shown: raw.shown }
    }

    fn postgres(&mut self, raw: RawPostgres) -> Postgres {
        self.check("postgres.host", check_host(&raw.host));
        if raw.port == 0 {
            self.check("postgres.port", Err("must not be 0".to_owned()));
        }
        self.check("postgres.database", check_identifier(&raw.database));
        self.check("postgres.user", check_identifier(&raw.user));
        self.check("postgres.password_file", check_secret_file(&raw.password_file));
        if raw.table.is_empty() {
            self.check("postgres.table", Err("must name at least one table".to_owned()));
        }
        self.at_most("postgres.table", raw.table.len(), TABLES_MAX);
        let tables: Vec<Table> = raw
            .table
            .into_iter()
            .take(TABLES_MAX)
            .enumerate()
            .map(|(index, table)| self.table(&format!("postgres.table[{index}]"), table))
            .collect();
        let names: Vec<String> =
            tables.iter().map(|table| format!("{}.{}", table.schema, table.name)).collect();
        self.unique("postgres.table", names.iter().map(String::as_str));
        self.at_most("postgres.functions", raw.functions.len(), FUNCTIONS_MAX);
        for function in &raw.functions {
            let parts = function.split_once('.').filter(|(schema, name)| {
                check_identifier(schema).is_ok() && check_identifier(name).is_ok()
            });
            if parts.is_none() {
                let reason = format!("{function:?} isn't a function's schema.name");
                self.check("postgres.functions", Err(reason));
            }
        }
        let budget = raw.budget;
        let budget = DatabaseBudget {
            rows: self.bounded("postgres.budget.rows", budget.rows, ROWS_DEFAULT, ROWS_MAX),
            seconds: self.bounded(
                "postgres.budget.seconds",
                budget.seconds,
                SECONDS_DEFAULT,
                SECONDS_MAX,
            ),
            cost: self.bounded("postgres.budget.cost", budget.cost, COST_DEFAULT, COST_MAX),
            reads_per_day: self.reads_per_day("postgres.budget", budget.reads_per_day),
        };
        Postgres {
            host: raw.host,
            port: raw.port,
            database: raw.database,
            user: raw.user,
            password_file: raw.password_file,
            tables,
            functions: raw.functions,
            budget,
        }
    }

    fn reads_per_day(&mut self, path: &str, given: Option<u32>) -> u32 {
        let path = format!("{path}.reads_per_day");
        self.bounded(&path, given, READS_PER_DAY_DEFAULT, READS_PER_DAY_MAX)
    }

    fn github(&mut self, raw: RawGithub) -> Github {
        if raw.reads.is_empty() {
            self.check("github.reads", Err("must name what may be read".to_owned()));
        }
        self.unique("github.reads", raw.reads.iter().map(|read| read.label()));
        let reads: std::collections::BTreeSet<GithubRead> = raw.reads.into_iter().collect();
        if reads.contains(&GithubRead::Files) == raw.files.is_empty() {
            self.check(
                "github.files",
                Err("must name files or folders if, and only if, reads has \"files\"".to_owned()),
            );
        }
        self.at_most("github.files", raw.files.len(), PATHS_MAX);
        for file in &raw.files {
            self.check("github.files", check_file_path(file));
        }
        let reads_per_day = self.reads_per_day("github", raw.reads_per_day);
        Github { reads, files: raw.files, reads_per_day }
    }

    fn site(&mut self, raw: RawSite) -> Site {
        self.check("site.url", check_site_url(&raw.url));
        let pages = raw.paths.map_or(Pages::Every, |paths| self.listed_pages(paths));
        let reads_per_day = self.reads_per_day("site", raw.reads_per_day);
        let audit = raw.audit.map(|audit| {
            self.check("site.audit.api_key_file", check_secret_file(&audit.api_key_file));
            let audits_per_day = self.bounded(
                "site.audit.audits_per_day",
                audit.audits_per_day,
                AUDITS_PER_DAY_DEFAULT,
                AUDITS_PER_DAY_MAX,
            );
            Audit { api_key_file: audit.api_key_file, audits_per_day }
        });
        Site { url: raw.url, pages, reads_per_day, audit }
    }

    fn listed_pages(&mut self, paths: Vec<String>) -> Pages {
        if paths.is_empty() {
            let reason = "must name a page, or be left out to allow every page";
            self.check("site.paths", Err(reason.to_owned()));
        }
        self.at_most("site.paths", paths.len(), PATHS_MAX);
        for path in &paths {
            self.check("site.paths", check_url_path(path));
            if path.contains('?') {
                self.check("site.paths", Err("must not have a query string".to_owned()));
            }
        }
        Pages::Listed(paths)
    }

    fn ask(&mut self, path: &str, raw: &mut RawQuery) -> Option<Ask> {
        let given = (raw.sql.take(), raw.promql.take(), raw.logql.take());
        let is_sql = given.0.is_some();
        if is_sql && raw.window_minutes.is_some() {
            self.check(path, Err("window_minutes is for promql and logql".to_owned()));
        }
        if !is_sql && (raw.value.is_some() || !raw.shown.is_empty()) {
            self.check(path, Err("value and shown are for sql".to_owned()));
        }
        let window_minutes = self.bounded(
            &format!("{path}.window_minutes"),
            raw.window_minutes,
            WINDOW_MINUTES_DEFAULT,
            WINDOW_MINUTES_MAX,
        );
        let query_path = |language: &str| format!("{path}.{language}");
        match given {
            (Some(sql), None, None) => {
                self.check(&query_path("sql"), check_sql(&sql));
                let Some(value) = raw.value.take() else {
                    self.check(path, Err("sql needs value: the column to compare".to_owned()));
                    return None;
                };
                self.check(&query_path("value"), check_identifier(&value));
                for column in &raw.shown {
                    self.check(&query_path("shown"), check_identifier(column));
                }
                Some(Ask::Sql { sql, value, shown: std::mem::take(&mut raw.shown) })
            },
            (None, Some(query), None) => {
                self.check(&query_path("promql"), check_promql(&query, window_minutes));
                Some(Ask::Promql { query, window_minutes })
            },
            (None, None, Some(pipeline)) => {
                self.check(&query_path("logql"), check_logql(&pipeline));
                if !(0.0..f64::from(LOG_LINES_COUNTED_MAX)).contains(&raw.threshold) {
                    self.check(
                        &query_path("threshold"),
                        Err(format!("must be in 0..{LOG_LINES_COUNTED_MAX} for logql")),
                    );
                }
                Some(Ask::Logql { pipeline, window_minutes })
            },
            _ => {
                self.check(path, Err("must have one of sql, promql or logql".to_owned()));
                None
            },
        }
    }

    fn query(&mut self, index: usize, mut raw: RawQuery) -> Option<SavedQuery> {
        let path = format!("query[{index}]");
        let name = match sentinel::config::ProbeName::parse(&raw.name) {
            Ok(name) => Some(name),
            Err(reason) => {
                self.check(&format!("{path}.name"), Err(reason.to_owned()));
                None
            },
        };
        self.check(&format!("{path}.owner"), check_owner(&raw.owner));
        self.check(&format!("{path}.asks"), check_prose(&raw.asks));
        if !raw.threshold.is_finite() {
            self.check(&format!("{path}.threshold"), Err("must be finite".to_owned()));
        }
        let ask = self.ask(&path, &mut raw);
        Some(SavedQuery {
            name: name?,
            owner: raw.owner,
            asks: raw.asks.trim().to_owned(),
            ask: ask?,
            threshold: Threshold { comparison: raw.op, value: raw.threshold },
        })
    }

    fn config(&mut self, raw: RawConfig) -> Config {
        self.check("project", check_slug(&raw.project));
        self.check("reads", check_prose(&raw.reads));
        let postgres = raw.postgres.map(|postgres| self.postgres(postgres));
        let github = raw.github.map(|github| self.github(github));
        let site = raw.site.map(|site| self.site(site));
        self.at_most("query", raw.query.len(), QUERIES_MAX);
        let queries: Vec<SavedQuery> = raw
            .query
            .into_iter()
            .take(QUERIES_MAX)
            .enumerate()
            .filter_map(|(index, query)| self.query(index, query))
            .collect();
        self.unique("query", queries.iter().map(|query| query.name.as_str()));
        if postgres.is_none() && queries.iter().any(|query| matches!(query.ask, Ask::Sql { .. })) {
            self.check("query", Err("sql needs a [postgres] table".to_owned()));
        }
        Config {
            project: raw.project,
            reads: raw.reads.trim().to_owned(),
            postgres,
            github,
            site,
            queries,
        }
    }
}

pub fn parse(input: &str) -> Result<Config, ParseError> {
    if input.len() > CONFIG_BYTES_MAX {
        return Err(ParseError::of(ValidationError::TooLarge { bytes: input.len() }));
    }
    let raw: RawConfig = toml::from_str(input).map_err(|error| {
        ParseError::of(ValidationError::Syntax { message: error.message().to_owned() })
    })?;
    let mut errors = Errors::default();
    let config = errors.config(raw);
    if errors.list.is_empty() { Ok(config) } else { Err(ParseError { errors: errors.list }) }
}
