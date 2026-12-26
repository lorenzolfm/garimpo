pub const INSIGHT_PROJECTS_MAX: u16 = 256;
pub const INSIGHT_TITLE_BYTES_MAX: usize = 200;
pub const INSIGHT_ACTION_BYTES_MAX: usize = 1024;
pub const INSIGHT_FINGERPRINT_BYTES_MAX: usize = 128;
pub const INSIGHT_SUMMARY_BYTES_MAX: usize = 512;
pub const INSIGHT_EXPECTED_IMPACT_BYTES_MAX: usize = 256;
pub const INSIGHT_OPTIONS_MAX: usize = 8;
pub const INSIGHT_OPTION_TITLE_BYTES_MAX: usize = 160;
pub const INSIGHT_OPTION_TRADEOFFS_BYTES_MAX: usize = 512;
pub const INSIGHT_EVIDENCE_SUMMARY_BYTES_MAX: usize = 512;
pub const INSIGHT_EVIDENCE_QUERY_BYTES_MAX: usize = 1024;
pub const INSIGHT_EVIDENCE_LINK_BYTES_MAX: usize = 512;
pub const INSIGHT_EVIDENCE_DETAILS_MAX: usize = 128;
pub const INSIGHT_EVIDENCE_DETAIL_BYTES_MAX: usize = 256;
pub const INSIGHT_CONFIDENCE_DEFAULT: f64 = 0.5;
pub const REFLECT_WINDOW_DAYS_DEFAULT: i16 = 7;
pub const REFLECT_WINDOW_DAYS_MAX: i16 = 365;
pub const REFLECT_MIN_RUNS_DEFAULT: i32 = 50;
pub const REFLECT_MIN_RUNS_MAX: i32 = 100_000;
pub const THRESHOLD_RATIO_DEFAULT: f64 = 0.10;

const _: () = assert!(INSIGHT_TITLE_BYTES_MAX > 0);
const _: () = assert!(INSIGHT_ACTION_BYTES_MAX > 0);
const _: () = assert!(INSIGHT_FINGERPRINT_BYTES_MAX > 0);
const _: () = assert!(INSIGHT_SUMMARY_BYTES_MAX > 0);
const _: () = assert!(INSIGHT_EXPECTED_IMPACT_BYTES_MAX > 0);
const _: () = assert!(INSIGHT_OPTIONS_MAX == 8);
const _: () = assert!(INSIGHT_OPTION_TITLE_BYTES_MAX <= INSIGHT_TITLE_BYTES_MAX);
const _: () = assert!(INSIGHT_CONFIDENCE_DEFAULT >= 0.0 && INSIGHT_CONFIDENCE_DEFAULT <= 1.0);
const _: () = assert!(REFLECT_WINDOW_DAYS_DEFAULT >= 1);
const _: () = assert!(REFLECT_WINDOW_DAYS_DEFAULT <= REFLECT_WINDOW_DAYS_MAX);
const _: () = assert!(REFLECT_MIN_RUNS_DEFAULT >= 1);
const _: () = assert!(REFLECT_MIN_RUNS_DEFAULT <= REFLECT_MIN_RUNS_MAX);
const _: () = assert!(THRESHOLD_RATIO_DEFAULT > 0.0);
const _: () = assert!(THRESHOLD_RATIO_DEFAULT <= 1.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InsightValueError(&'static str);

impl InsightValueError {
    #[must_use]
    pub const fn new(message: &'static str) -> Self {
        Self(message)
    }
}

impl std::fmt::Display for InsightValueError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for InsightValueError {}

crate::types::diesel_macros::sql_enum! {
    pub InsightMetric as crate::schema::sql_types::InsightMetric,
    "insight_metric",
    error: InsightValueError {
        RunDurationP50 => "run_duration_p50",
        RunDurationP95 => "run_duration_p95",
        JobDurationP50 => "job_duration_p50",
        JobDurationP95 => "job_duration_p95",
        QueueWaitP50 => "queue_wait_p50",
        QueueWaitP95 => "queue_wait_p95",
        WorkerUtilisation => "worker_utilisation",
        FailureRate => "failure_rate",
        InfraFailureRate => "infra_failure_rate",
        CodeFailureRate => "code_failure_rate",
        FlakyRate => "flaky_rate",
        MutationClusterSurvivors => "mutation_cluster_survivors",
    }
}

impl InsightMetric {
    #[must_use]
    pub const fn is_ratio(self) -> bool {
        matches!(
            self,
            Self::WorkerUtilisation
                | Self::FailureRate
                | Self::InfraFailureRate
                | Self::CodeFailureRate
                | Self::FlakyRate
        )
    }

    #[must_use]
    pub const fn is_count(self) -> bool {
        matches!(self, Self::MutationClusterSurvivors)
    }

    #[must_use]
    pub const fn allows_scope_kind(self, kind: InsightScopeKind) -> bool {
        match self {
            Self::WorkerUtilisation => matches!(kind, InsightScopeKind::Machine),
            Self::RunDurationP50 | Self::RunDurationP95 | Self::MutationClusterSurvivors => {
                matches!(kind, InsightScopeKind::Project)
            },
            Self::JobDurationP50
            | Self::JobDurationP95
            | Self::QueueWaitP50
            | Self::QueueWaitP95
            | Self::FailureRate
            | Self::InfraFailureRate
            | Self::CodeFailureRate
            | Self::FlakyRate => true,
        }
    }

    #[must_use]
    pub const fn default_signal_kind(self) -> InsightSignalKind {
        match self {
            Self::MutationClusterSurvivors => InsightSignalKind::Mutation,
            Self::RunDurationP50
            | Self::RunDurationP95
            | Self::JobDurationP50
            | Self::JobDurationP95
            | Self::QueueWaitP50
            | Self::QueueWaitP95
            | Self::WorkerUtilisation
            | Self::FailureRate
            | Self::InfraFailureRate
            | Self::CodeFailureRate
            | Self::FlakyRate => InsightSignalKind::Ci,
        }
    }
}

crate::types::diesel_macros::sql_enum! {
    pub InsightScopeKind as crate::schema::sql_types::InsightScopeKind,
    "insight_scope_kind",
    error: InsightValueError {
        Project => "project",
        Check => "check",
        Machine => "machine",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub InsightSignalKind as crate::schema::sql_types::InsightSignalKind,
    "insight_signal_kind",
    error: InsightValueError {
        Fuzz => "fuzz",
        Mutation => "mutation",
        Logs => "logs",
        Metrics => "metrics",
        Traces => "traces",
        Ci => "ci",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub InsightState as crate::schema::sql_types::InsightState,
    "insight_state",
    error: InsightValueError {
        Open => "open",
        Tracking => "tracking",
        Improved => "improved",
        NoChange => "no_change",
        Worse => "worse",
        Dismissed => "dismissed",
    }
}

pub const FINDING_COPY_PREFIXES: [&str; 3] =
    ["logs:sentinel:", "metrics:sentinel:", "traces:sentinel:"];

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::InsightFingerprint)]
pub struct InsightFingerprint(String);

impl InsightFingerprint {
    pub fn parse(raw: String) -> Result<Self, InsightValueError> {
        if raw.is_empty() || raw.len() > INSIGHT_FINGERPRINT_BYTES_MAX {
            return Err(InsightValueError("insight fingerprint must be 1..=128 bytes"));
        }
        let bytes = raw.as_bytes();
        if !matches!(bytes[0], b'a'..=b'z' | b'0'..=b'9') {
            return Err(InsightValueError(
                "insight fingerprint must start with a lowercase letter or digit",
            ));
        }
        if !bytes.iter().all(
            |byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b':' | b'/' | b'-'),
        ) {
            return Err(InsightValueError("insight fingerprint contains disallowed characters"));
        }
        Ok(Self(raw))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn copied_finding(&self) -> Option<crate::types::sentinel::SentinelFingerprint> {
        let mut prefixes = FINDING_COPY_PREFIXES.into_iter();
        prefixes.find_map(|prefix| self.0.strip_prefix(prefix)).and_then(|rest| rest.parse().ok())
    }

    #[must_use]
    pub fn copies_of(finding: &crate::types::sentinel::SentinelFingerprint) -> [Self; 3] {
        FINDING_COPY_PREFIXES.map(|prefix| Self(format!("{prefix}{finding}")))
    }
}

impl std::fmt::Display for InsightFingerprint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::InsightFingerprint, diesel::pg::Pg>
    for InsightFingerprint
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::InsightFingerprint, diesel::pg::Pg>
    for InsightFingerprint
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::InsightSummary)]
pub struct InsightSummary(String);

impl InsightSummary {
    pub fn parse(raw: String) -> Result<Self, InsightValueError> {
        if raw.is_empty() || raw.len() > INSIGHT_SUMMARY_BYTES_MAX {
            return Err(InsightValueError("insight summary must be 1..=512 bytes"));
        }
        if raw.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f)) {
            return Err(InsightValueError(
                "insight summary contains disallowed control characters",
            ));
        }
        Ok(Self(raw))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for InsightSummary {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::InsightSummary, diesel::pg::Pg>
    for InsightSummary
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::InsightSummary, diesel::pg::Pg>
    for InsightSummary
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::InsightExpectedImpact)]
pub struct InsightExpectedImpact(String);

impl InsightExpectedImpact {
    pub fn parse(raw: String) -> Result<Self, InsightValueError> {
        if raw.is_empty() || raw.len() > INSIGHT_EXPECTED_IMPACT_BYTES_MAX {
            return Err(InsightValueError("expected impact must be 1..=256 bytes"));
        }
        if raw.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
            return Err(InsightValueError("expected impact must not contain control characters"));
        }
        Ok(Self(raw))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for InsightExpectedImpact {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::InsightExpectedImpact, diesel::pg::Pg>
    for InsightExpectedImpact
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::InsightExpectedImpact, diesel::pg::Pg>
    for InsightExpectedImpact
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(Into::into)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InsightConfidence(f64);

impl Eq for InsightConfidence {}

impl InsightConfidence {
    pub const DEFAULT: Self = Self(INSIGHT_CONFIDENCE_DEFAULT);

    pub fn try_new(value: f64) -> Result<Self, InsightValueError> {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(InsightValueError("insight confidence must be finite and in 0.0..=1.0"));
        }
        let normalized = if value == 0.0 { 0.0 } else { value };
        Ok(Self(normalized))
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InsightRankScore(f64);

impl Eq for InsightRankScore {}

impl InsightRankScore {
    pub const ZERO: Self = Self(0.0);

    pub fn try_new(value: f64) -> Result<Self, InsightValueError> {
        if !value.is_finite() || value < 0.0 {
            return Err(InsightValueError("insight rank score must be finite and non-negative"));
        }
        let normalized = if value == 0.0 { 0.0 } else { value };
        Ok(Self(normalized))
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OptionEffort {
    Low,
    Medium,
    High,
}

impl OptionEffort {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, InsightValueError> {
        match raw {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            _ => Err(InsightValueError("option effort must be low, medium, or high")),
        }
    }
}

impl std::fmt::Display for OptionEffort {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OptionRatings {
    pub impact: OptionEffort,
    pub scope: OptionEffort,
    pub risk: OptionEffort,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsightOption {
    title: String,
    tradeoffs: String,
    effort: OptionEffort,
    recommended: bool,
    ratings: Option<OptionRatings>,
}

impl InsightOption {
    pub fn try_new(
        title: String,
        tradeoffs: String,
        effort: OptionEffort,
        recommended: bool,
    ) -> Result<Self, InsightValueError> {
        let option = Self { title, tradeoffs, effort, recommended, ratings: None };
        option.validate()?;
        Ok(option)
    }

    #[must_use]
    pub fn rated(self, ratings: OptionRatings) -> Self {
        Self { ratings: Some(ratings), ..self }
    }

    #[must_use]
    pub const fn ratings(&self) -> Option<OptionRatings> {
        self.ratings
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[must_use]
    pub fn tradeoffs(&self) -> &str {
        &self.tradeoffs
    }

    #[must_use]
    pub const fn effort(&self) -> OptionEffort {
        self.effort
    }

    #[must_use]
    pub const fn recommended(&self) -> bool {
        self.recommended
    }

    #[must_use]
    pub fn as_insight_title(&self) -> InsightTitle {
        InsightTitle::parse(self.title.clone())
            .unwrap_or_else(|_| unreachable!("InsightOption title satisfies InsightTitle bounds"))
    }

    pub fn validate(&self) -> Result<(), InsightValueError> {
        if self.title.is_empty() || self.title.len() > INSIGHT_OPTION_TITLE_BYTES_MAX {
            return Err(InsightValueError("option title must be 1..=160 bytes"));
        }
        if self.title.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
            return Err(InsightValueError("option title must not contain control characters"));
        }
        if self.tradeoffs.is_empty() || self.tradeoffs.len() > INSIGHT_OPTION_TRADEOFFS_BYTES_MAX {
            return Err(InsightValueError("option tradeoffs must be 1..=512 bytes"));
        }
        if self.tradeoffs.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f)) {
            return Err(InsightValueError(
                "option tradeoffs contain disallowed control characters",
            ));
        }
        Ok(())
    }

    fn from_json(value: &serde_json::Value) -> Result<Self, InsightValueError> {
        let object =
            value.as_object().ok_or(InsightValueError("insight option must be a JSON object"))?;
        let title = object
            .get("title")
            .and_then(serde_json::Value::as_str)
            .ok_or(InsightValueError("insight option missing string title"))?
            .to_owned();
        let tradeoffs = object
            .get("tradeoffs")
            .and_then(serde_json::Value::as_str)
            .ok_or(InsightValueError("insight option missing string tradeoffs"))?
            .to_owned();
        let effort_raw = object
            .get("effort")
            .and_then(serde_json::Value::as_str)
            .ok_or(InsightValueError("insight option missing string effort"))?;
        let effort = OptionEffort::parse(effort_raw)?;
        let recommended = match object.get("recommended") {
            None | Some(serde_json::Value::Null) => false,
            Some(serde_json::Value::Bool(flag)) => *flag,
            Some(_) => return Err(InsightValueError("insight option recommended must be a bool")),
        };
        let level = |name: &str| match object.get(name) {
            None | Some(serde_json::Value::Null) => Ok(None),
            Some(serde_json::Value::String(raw)) => OptionEffort::parse(raw).map(Some),
            Some(_) => Err(InsightValueError("insight option ratings must be strings")),
        };
        let ratings = match (level("impact")?, level("scope")?, level("risk")?) {
            (Some(impact), Some(scope), Some(risk)) => Some(OptionRatings { impact, scope, risk }),
            (None, None, None) => None,
            _ => return Err(InsightValueError("insight option needs all three ratings or none")),
        };
        let option = Self::try_new(title, tradeoffs, effort, recommended)?;
        Ok(Self { ratings, ..option })
    }

    fn to_json(&self) -> serde_json::Value {
        let mut map = serde_json::Map::with_capacity(7);
        map.insert("title".to_owned(), serde_json::Value::String(self.title.clone()));
        map.insert("tradeoffs".to_owned(), serde_json::Value::String(self.tradeoffs.clone()));
        map.insert("effort".to_owned(), serde_json::Value::String(self.effort.as_str().to_owned()));
        map.insert("recommended".to_owned(), serde_json::Value::Bool(self.recommended));
        if let Some(OptionRatings { impact, scope, risk }) = self.ratings {
            for (name, level) in [("impact", impact), ("scope", scope), ("risk", risk)] {
                map.insert(name.to_owned(), serde_json::Value::String(level.as_str().to_owned()));
            }
        }
        serde_json::Value::Object(map)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InsightOptions(Vec<InsightOption>);

impl InsightOptions {
    #[must_use]
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn try_new(options: Vec<InsightOption>) -> Result<Self, InsightValueError> {
        if options.len() > INSIGHT_OPTIONS_MAX {
            return Err(InsightValueError("at most 8 solution options are allowed"));
        }
        for option in &options {
            option.validate()?;
        }
        Ok(Self(options))
    }

    pub fn from_json(value: &serde_json::Value) -> Result<Self, InsightValueError> {
        let items =
            value.as_array().ok_or(InsightValueError("insight options must be a JSON array"))?;
        if items.len() > INSIGHT_OPTIONS_MAX {
            return Err(InsightValueError("at most 8 solution options are allowed"));
        }
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            out.push(InsightOption::from_json(item)?);
        }
        Ok(Self(out))
    }

    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::Value::Array(self.0.iter().map(InsightOption::to_json).collect())
    }

    #[must_use]
    pub fn as_slice(&self) -> &[InsightOption] {
        &self.0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InsightEvidenceInput {
    pub summary: String,
    pub metric_name: Option<String>,
    pub query: Option<String>,
    pub link: Option<String>,
    pub link_label: Option<String>,
    pub sample_count: u32,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InsightEvidence {
    summary: String,
    metric_name: Option<String>,
    query: Option<String>,
    link: Option<String>,
    link_label: Option<String>,
    sample_count: u32,
    details: Vec<String>,
    affected_projects: Vec<(crate::types::ProjectId, crate::types::ProjectSlug)>,
}

#[must_use]
pub fn is_safe_evidence_link(link: &str) -> bool {
    if link.is_empty()
        || link.len() > INSIGHT_EVIDENCE_LINK_BYTES_MAX
        || link.bytes().any(|byte| byte <= 0x20 || byte == 0x7f)
    {
        return false;
    }
    if link.starts_with('/') {
        return !link.starts_with("//");
    }
    link.starts_with("https://") || link.starts_with("http://")
}

fn optional_json_string(
    map: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Option<String>, InsightValueError> {
    match map.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(InsightValueError("evidence field must be a string")),
    }
}

impl InsightEvidence {
    pub fn try_new(input: InsightEvidenceInput) -> Result<Self, InsightValueError> {
        let evidence = Self {
            summary: input.summary,
            metric_name: input.metric_name,
            query: input.query,
            link: input.link,
            link_label: input.link_label,
            sample_count: input.sample_count,
            details: input.details,
            affected_projects: Vec::new(),
        };
        evidence.validate()?;
        Ok(evidence)
    }

    #[must_use]
    pub fn summary(&self) -> &str {
        &self.summary
    }

    #[must_use]
    pub fn metric_name(&self) -> Option<&str> {
        self.metric_name.as_deref()
    }

    #[must_use]
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    #[must_use]
    pub fn link(&self) -> Option<&str> {
        self.link.as_deref()
    }

    #[must_use]
    pub fn link_label(&self) -> Option<&str> {
        self.link_label.as_deref()
    }

    #[must_use]
    pub const fn sample_count(&self) -> u32 {
        self.sample_count
    }

    #[must_use]
    pub fn details(&self) -> &[String] {
        &self.details
    }

    #[must_use]
    pub fn affected_projects(&self) -> &[(crate::types::ProjectId, crate::types::ProjectSlug)] {
        &self.affected_projects
    }

    pub fn with_affected_projects(
        mut self,
        projects: Vec<(crate::types::ProjectId, crate::types::ProjectSlug)>,
    ) -> Result<Self, InsightValueError> {
        self.affected_projects = projects;
        self.validate()?;
        Ok(self)
    }

    pub fn validate(&self) -> Result<(), InsightValueError> {
        if self.summary.len() > INSIGHT_EVIDENCE_SUMMARY_BYTES_MAX {
            return Err(InsightValueError("evidence summary exceeds 512 bytes"));
        }
        if self.summary.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f)) {
            return Err(InsightValueError("evidence summary contains disallowed characters"));
        }
        if let Some(metric_name) = self.metric_name.as_deref()
            && (metric_name.is_empty()
                || metric_name.len() > 128
                || metric_name.bytes().any(|byte| byte <= 0x1f || byte == 0x7f))
        {
            return Err(InsightValueError("invalid evidence metric_name"));
        }
        if let Some(query) = self.query.as_deref()
            && (query.is_empty()
                || query.len() > INSIGHT_EVIDENCE_QUERY_BYTES_MAX
                || query.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f)))
        {
            return Err(InsightValueError("invalid evidence query"));
        }
        if let Some(link) = self.link.as_deref()
            && !is_safe_evidence_link(link)
        {
            return Err(InsightValueError("evidence link must be a safe relative or http(s) URL"));
        }
        if let Some(label) = self.link_label.as_deref()
            && (label.is_empty()
                || label.len() > 128
                || label.bytes().any(|byte| byte <= 0x1f || byte == 0x7f))
        {
            return Err(InsightValueError("invalid evidence link_label"));
        }
        if self.affected_projects.len() > usize::from(INSIGHT_PROJECTS_MAX) {
            return Err(InsightValueError("too many affected projects"));
        }
        if self.details.len() > INSIGHT_EVIDENCE_DETAILS_MAX {
            return Err(InsightValueError("evidence details exceed maximum count"));
        }
        for detail in &self.details {
            if detail.is_empty()
                || detail.len() > INSIGHT_EVIDENCE_DETAIL_BYTES_MAX
                || detail.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f))
            {
                return Err(InsightValueError("invalid evidence detail entry"));
            }
        }
        Ok(())
    }

    pub fn from_json(value: &serde_json::Value) -> Result<Self, InsightValueError> {
        let map =
            value.as_object().ok_or(InsightValueError("insight evidence must be a JSON object"))?;
        let summary = optional_json_string(map, "summary")?.unwrap_or_default();
        let metric_name = optional_json_string(map, "metric_name")?;
        let query = optional_json_string(map, "query")?;
        let link = optional_json_string(map, "link")?;
        let link_label = optional_json_string(map, "link_label")?;
        let sample_count = match map.get("sample_count") {
            None | Some(serde_json::Value::Null) => 0,
            Some(raw) => raw
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or(InsightValueError("evidence sample_count must fit u32"))?,
        };
        let details = match map.get("details") {
            None | Some(serde_json::Value::Null) => Vec::new(),
            Some(serde_json::Value::Array(items)) => {
                if items.len() > INSIGHT_EVIDENCE_DETAILS_MAX {
                    return Err(InsightValueError("evidence details exceed maximum count"));
                }
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    let text = item
                        .as_str()
                        .ok_or(InsightValueError("evidence detail must be a string"))?;
                    out.push(text.to_owned());
                }
                out
            },
            Some(_) => return Err(InsightValueError("evidence details must be an array")),
        };
        let mut projects = Vec::new();
        if let Some(raw) = map.get("affected_projects") {
            let invalid = InsightValueError("invalid affected projects");
            let entries = raw.as_array().ok_or(invalid)?;
            if entries.len() > usize::from(INSIGHT_PROJECTS_MAX) {
                return Err(invalid);
            }
            for entry in entries {
                let id = crate::types::ProjectId::try_from(entry["id"].as_i64().ok_or(invalid)?)
                    .map_err(|_| invalid)?;
                let slug =
                    crate::types::ProjectSlug::try_from(entry["slug"].as_str().ok_or(invalid)?)
                        .map_err(|_| invalid)?;
                projects.push((id, slug));
            }
        }
        Self::try_new(InsightEvidenceInput {
            summary,
            metric_name,
            query,
            link,
            link_label,
            sample_count,
            details,
        })?
        .with_affected_projects(projects)
    }

    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        assert!(self.validate().is_ok());
        let mut map = serde_json::Map::new();
        if !self.summary.is_empty() {
            map.insert("summary".to_owned(), serde_json::Value::String(self.summary.clone()));
        }
        if let Some(metric_name) = self.metric_name.as_ref() {
            map.insert("metric_name".to_owned(), serde_json::Value::String(metric_name.clone()));
        }
        if let Some(query) = self.query.as_ref() {
            map.insert("query".to_owned(), serde_json::Value::String(query.clone()));
        }
        if let Some(link) = self.link.as_ref() {
            map.insert("link".to_owned(), serde_json::Value::String(link.clone()));
        }
        if let Some(link_label) = self.link_label.as_ref() {
            map.insert("link_label".to_owned(), serde_json::Value::String(link_label.clone()));
        }
        if self.sample_count > 0 {
            map.insert(
                "sample_count".to_owned(),
                serde_json::Value::Number(serde_json::Number::from(self.sample_count)),
            );
        }
        if !self.affected_projects.is_empty() {
            let projects = self
                .affected_projects
                .iter()
                .map(|(id, slug)| serde_json::json!({"id": **id, "slug": slug.as_str()}))
                .collect();
            map.insert("affected_projects".to_owned(), serde_json::Value::Array(projects));
        }
        if !self.details.is_empty() {
            map.insert(
                "details".to_owned(),
                serde_json::Value::Array(
                    self.details.iter().cloned().map(serde_json::Value::String).collect(),
                ),
            );
        }
        serde_json::Value::Object(map)
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::InsightTitle)]
pub struct InsightTitle(String);

impl InsightTitle {
    pub fn parse(raw: String) -> Result<Self, InsightValueError> {
        if raw.is_empty() || raw.len() > INSIGHT_TITLE_BYTES_MAX {
            return Err(InsightValueError("insight title must be 1..=200 bytes"));
        }
        if raw.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
            return Err(InsightValueError("insight title must not contain control characters"));
        }
        Ok(Self(raw))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for InsightTitle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::InsightTitle, diesel::pg::Pg>
    for InsightTitle
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::InsightTitle, diesel::pg::Pg>
    for InsightTitle
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::InsightAction)]
pub struct InsightAction(String);

impl InsightAction {
    pub fn parse(raw: String) -> Result<Self, InsightValueError> {
        if raw.is_empty() || raw.len() > INSIGHT_ACTION_BYTES_MAX {
            return Err(InsightValueError("insight action must be 1..=1024 bytes"));
        }
        if raw.bytes().any(|byte| matches!(byte, 0x00..=0x08 | 0x0b..=0x1f | 0x7f)) {
            return Err(InsightValueError("insight action contains disallowed control characters"));
        }
        Ok(Self(raw))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for InsightAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::InsightAction, diesel::pg::Pg>
    for InsightAction
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::InsightAction, diesel::pg::Pg>
    for InsightAction
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(Into::into)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum InsightScope {
    Project,
    Check(crate::types::JobName),
    Machine(crate::types::WorkerName),
}

impl InsightScope {
    #[must_use]
    pub const fn kind(&self) -> InsightScopeKind {
        match self {
            Self::Project => InsightScopeKind::Project,
            Self::Check(_) => InsightScopeKind::Check,
            Self::Machine(_) => InsightScopeKind::Machine,
        }
    }

    #[must_use]
    pub fn scope_value(&self) -> Option<crate::types::NonEmptyText> {
        match self {
            Self::Project => None,
            Self::Check(name) => Some(
                crate::types::NonEmptyText::try_from(name.as_str().to_owned())
                    .unwrap_or_else(|_| unreachable!("JobName is non-empty without NUL")),
            ),
            Self::Machine(name) => Some(
                crate::types::NonEmptyText::try_from(name.as_str().to_owned())
                    .unwrap_or_else(|_| unreachable!("WorkerName is non-empty without NUL")),
            ),
        }
    }

    pub fn from_stored(
        kind: InsightScopeKind,
        value: Option<crate::types::NonEmptyText>,
    ) -> Result<Self, InsightValueError> {
        match (kind, value) {
            (InsightScopeKind::Project, None) => Ok(Self::Project),
            (InsightScopeKind::Check, Some(raw)) => {
                let name = crate::types::JobName::try_from(raw.into_string())
                    .map_err(|_| InsightValueError("invalid check name in insight scope"))?;
                Ok(Self::Check(name))
            },
            (InsightScopeKind::Machine, Some(raw)) => {
                let name = crate::types::WorkerName::try_from(raw.into_string())
                    .map_err(|_| InsightValueError("invalid machine name in insight scope"))?;
                Ok(Self::Machine(name))
            },
            _ => Err(InsightValueError("insight scope_kind and scope_value disagree")),
        }
    }
}

impl std::fmt::Display for InsightScope {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Project => formatter.write_str("project"),
            Self::Check(name) => write!(formatter, "check:{}", name.as_str()),
            Self::Machine(name) => write!(formatter, "machine:{}", name.as_str()),
        }
    }
}

impl std::str::FromStr for InsightScope {
    type Err = InsightValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "project" {
            return Ok(Self::Project);
        }
        if let Some(check) = text.strip_prefix("check:") {
            let name = crate::types::JobName::try_from(check)
                .map_err(|_| InsightValueError("invalid check name after 'check:'"))?;
            return Ok(Self::Check(name));
        }
        if let Some(machine) = text.strip_prefix("machine:") {
            let name = crate::types::WorkerName::try_from(machine)
                .map_err(|_| InsightValueError("invalid machine name after 'machine:'"))?;
            return Ok(Self::Machine(name));
        }
        Err(InsightValueError("scope must be 'project', 'check:<name>', or 'machine:<name>'"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InsightTarget {
    metric: InsightMetric,
    scope: InsightScope,
}

impl InsightTarget {
    pub fn try_new(metric: InsightMetric, scope: InsightScope) -> Result<Self, InsightValueError> {
        if !metric.allows_scope_kind(scope.kind()) {
            return Err(InsightValueError("metric and scope kind are not compatible"));
        }
        Ok(Self { metric, scope })
    }

    #[must_use]
    pub const fn metric(&self) -> InsightMetric {
        self.metric
    }

    #[must_use]
    pub const fn scope(&self) -> &InsightScope {
        &self.scope
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricValue {
    metric: InsightMetric,
    value: f64,
}

impl Eq for MetricValue {}

impl MetricValue {
    pub fn try_new(metric: InsightMetric, value: f64) -> Result<Self, InsightValueError> {
        if !value.is_finite() || value < 0.0 {
            return Err(InsightValueError("metric value must be finite and non-negative"));
        }
        if metric.is_ratio() && value > 1.0 {
            return Err(InsightValueError("ratio metric value must be in 0.0..=1.0"));
        }
        if metric.is_count() && (value.fract() != 0.0 || value > f64::from(u32::MAX)) {
            return Err(InsightValueError(
                "count metric value must be a whole number within u32::MAX",
            ));
        }
        let normalized = if value == 0.0 { 0.0 } else { value };
        assert!(normalized.is_finite());
        assert!(normalized >= 0.0);
        if metric.is_ratio() {
            assert!(normalized <= 1.0);
        }
        if metric.is_count() {
            assert_eq!(normalized.fract(), 0.0);
            assert!(normalized <= f64::from(u32::MAX));
        }
        Ok(Self { metric, value: normalized })
    }

    #[must_use]
    pub const fn metric(self) -> InsightMetric {
        self.metric
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.value
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThresholdRatio(f64);

impl Eq for ThresholdRatio {}

impl ThresholdRatio {
    pub const DEFAULT: Self = Self(THRESHOLD_RATIO_DEFAULT);

    pub fn try_new(value: f64) -> Result<Self, InsightValueError> {
        if !value.is_finite() || value <= 0.0 || value > 1.0 {
            return Err(InsightValueError("threshold ratio must be finite and in (0.0, 1.0]"));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReflectWindowDays(crate::types::PositiveSmallint);

impl ReflectWindowDays {
    #[must_use]
    pub fn default_days() -> Self {
        Self::try_new(REFLECT_WINDOW_DAYS_DEFAULT)
            .unwrap_or_else(|_| unreachable!("REFLECT_WINDOW_DAYS_DEFAULT is valid"))
    }

    pub fn try_new(days: i16) -> Result<Self, InsightValueError> {
        if !(1..=REFLECT_WINDOW_DAYS_MAX).contains(&days) {
            return Err(InsightValueError("reflect window days must be in 1..=365"));
        }
        let positive = crate::types::PositiveSmallint::try_from(days)
            .map_err(|_| InsightValueError("reflect window days must be positive"))?;
        Ok(Self(positive))
    }

    #[must_use]
    pub const fn as_sql(self) -> crate::types::PositiveSmallint {
        self.0
    }

    #[must_use]
    pub fn days(self) -> i16 {
        *self.0
    }

    #[must_use]
    pub fn duration(self) -> time::Duration {
        time::Duration::days(i64::from(*self.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReflectMinRuns(crate::types::PositiveInteger);

impl ReflectMinRuns {
    #[must_use]
    pub fn default_runs() -> Self {
        Self::try_new(REFLECT_MIN_RUNS_DEFAULT)
            .unwrap_or_else(|_| unreachable!("REFLECT_MIN_RUNS_DEFAULT is valid"))
    }

    pub fn try_new(runs: i32) -> Result<Self, InsightValueError> {
        if !(1..=REFLECT_MIN_RUNS_MAX).contains(&runs) {
            return Err(InsightValueError("reflect min runs must be in 1..=100000"));
        }
        let positive = crate::types::PositiveInteger::try_from(runs)
            .map_err(|_| InsightValueError("reflect min runs must be positive"))?;
        Ok(Self(positive))
    }

    #[must_use]
    pub const fn as_sql(self) -> crate::types::PositiveInteger {
        self.0
    }

    #[must_use]
    pub fn runs(self) -> u32 {
        u32::try_from(*self.0).unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsightOutcomeState {
    Improved,
    NoChange,
    Worse,
}

impl InsightOutcomeState {
    #[must_use]
    pub const fn as_state(self) -> InsightState {
        match self {
            Self::Improved => InsightState::Improved,
            Self::NoChange => InsightState::NoChange,
            Self::Worse => InsightState::Worse,
        }
    }

    #[must_use]
    pub const fn allows_recheck_transition(self, next: Self) -> bool {
        match self {
            Self::Improved => matches!(next, Self::Improved | Self::Worse),
            Self::NoChange => matches!(next, Self::NoChange | Self::Worse),
            Self::Worse => matches!(next, Self::Worse),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InsightEvaluation {
    result_value: MetricValue,
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
    sample_count: crate::types::NonNegativeInteger,
    evaluated_at: time::OffsetDateTime,
}

impl InsightEvaluation {
    pub fn try_new(
        result_value: MetricValue,
        window_start: time::OffsetDateTime,
        window_end: time::OffsetDateTime,
        sample_count: crate::types::NonNegativeInteger,
        evaluated_at: time::OffsetDateTime,
    ) -> Result<Self, InsightValueError> {
        if window_end <= window_start {
            return Err(InsightValueError("evaluation window_end must be after window_start"));
        }
        if evaluated_at < window_end {
            return Err(InsightValueError("evaluated_at must not precede evaluation window_end"));
        }
        Ok(Self { result_value, window_start, window_end, sample_count, evaluated_at })
    }

    #[must_use]
    pub const fn result_value(&self) -> MetricValue {
        self.result_value
    }

    #[must_use]
    pub const fn window_start(&self) -> time::OffsetDateTime {
        self.window_start
    }

    #[must_use]
    pub const fn window_end(&self) -> time::OffsetDateTime {
        self.window_end
    }

    #[must_use]
    pub const fn sample_count(&self) -> crate::types::NonNegativeInteger {
        self.sample_count
    }

    #[must_use]
    pub const fn evaluated_at(&self) -> time::OffsetDateTime {
        self.evaluated_at
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InsightLifecycle {
    Open {
        github_issue_number: Option<crate::types::PositiveInteger>,
    },
    Dismissed {
        github_issue_number: Option<crate::types::PositiveInteger>,
    },
    Tracking {
        github_issue_number: crate::types::PositiveInteger,
        tracking_started_at: time::OffsetDateTime,
    },
    Improved {
        github_issue_number: crate::types::PositiveInteger,
        tracking_started_at: time::OffsetDateTime,
        evaluation: InsightEvaluation,
    },
    NoChange {
        github_issue_number: crate::types::PositiveInteger,
        tracking_started_at: time::OffsetDateTime,
        evaluation: InsightEvaluation,
    },
    Worse {
        github_issue_number: crate::types::PositiveInteger,
        tracking_started_at: time::OffsetDateTime,
        evaluation: InsightEvaluation,
    },
}

impl InsightLifecycle {
    #[must_use]
    pub const fn state(&self) -> InsightState {
        match self {
            Self::Open { .. } => InsightState::Open,
            Self::Dismissed { .. } => InsightState::Dismissed,
            Self::Tracking { .. } => InsightState::Tracking,
            Self::Improved { .. } => InsightState::Improved,
            Self::NoChange { .. } => InsightState::NoChange,
            Self::Worse { .. } => InsightState::Worse,
        }
    }

    #[must_use]
    pub const fn github_issue_number(&self) -> Option<crate::types::PositiveInteger> {
        match *self {
            Self::Open { github_issue_number } | Self::Dismissed { github_issue_number } => {
                github_issue_number
            },
            Self::Tracking { github_issue_number, .. }
            | Self::Improved { github_issue_number, .. }
            | Self::NoChange { github_issue_number, .. }
            | Self::Worse { github_issue_number, .. } => Some(github_issue_number),
        }
    }

    #[must_use]
    pub const fn tracking_started_at(&self) -> Option<time::OffsetDateTime> {
        match *self {
            Self::Open { .. } | Self::Dismissed { .. } => None,
            Self::Tracking { tracking_started_at, .. }
            | Self::Improved { tracking_started_at, .. }
            | Self::NoChange { tracking_started_at, .. }
            | Self::Worse { tracking_started_at, .. } => Some(tracking_started_at),
        }
    }

    #[must_use]
    pub const fn evaluation(&self) -> Option<&InsightEvaluation> {
        match self {
            Self::Open { .. } | Self::Dismissed { .. } | Self::Tracking { .. } => None,
            Self::Improved { evaluation, .. }
            | Self::NoChange { evaluation, .. }
            | Self::Worse { evaluation, .. } => Some(evaluation),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scope_parsing_and_metric_compatibility() {
        let project: crate::types::insights::InsightScope = "project".parse().unwrap();
        assert_eq!(project, crate::types::insights::InsightScope::Project);
        let check: crate::types::insights::InsightScope = "check:nix-flake-check".parse().unwrap();
        assert_eq!(check.to_string(), "check:nix-flake-check");
        let machine: crate::types::insights::InsightScope = "machine:homelab-2".parse().unwrap();
        assert_eq!(machine.to_string(), "machine:homelab-2");
        assert!("invalid".parse::<crate::types::insights::InsightScope>().is_err());

        assert!(
            crate::types::insights::InsightTarget::try_new(
                crate::types::insights::InsightMetric::WorkerUtilisation,
                machine.clone(),
            )
            .is_ok()
        );
        assert!(
            crate::types::insights::InsightTarget::try_new(
                crate::types::insights::InsightMetric::WorkerUtilisation,
                check.clone(),
            )
            .is_err()
        );
        assert!(
            crate::types::insights::InsightTarget::try_new(
                crate::types::insights::InsightMetric::RunDurationP95,
                project,
            )
            .is_ok()
        );
        assert!(
            crate::types::insights::InsightTarget::try_new(
                crate::types::insights::InsightMetric::RunDurationP95,
                check,
            )
            .is_err()
        );
    }

    #[test]
    fn metric_value_and_threshold_reject_invalid_numbers() {
        assert!(
            crate::types::insights::MetricValue::try_new(
                crate::types::insights::InsightMetric::FlakyRate,
                1.5,
            )
            .is_err()
        );
        assert!(
            crate::types::insights::MetricValue::try_new(
                crate::types::insights::InsightMetric::JobDurationP95,
                f64::NAN,
            )
            .is_err()
        );
        assert!(
            crate::types::insights::MetricValue::try_new(
                crate::types::insights::InsightMetric::JobDurationP95,
                -1.0,
            )
            .is_err()
        );
        assert!(
            crate::types::insights::MetricValue::try_new(
                crate::types::insights::InsightMetric::MutationClusterSurvivors,
                3.5,
            )
            .is_err()
        );
        assert!(
            crate::types::insights::MetricValue::try_new(
                crate::types::insights::InsightMetric::MutationClusterSurvivors,
                f64::from(u32::MAX) + 1.0,
            )
            .is_err()
        );
        assert!(
            crate::types::insights::MetricValue::try_new(
                crate::types::insights::InsightMetric::MutationClusterSurvivors,
                5.0,
            )
            .is_ok()
        );
        assert_eq!(
            crate::types::insights::InsightMetric::MutationClusterSurvivors.default_signal_kind(),
            crate::types::insights::InsightSignalKind::Mutation
        );
        assert_eq!(
            crate::types::insights::InsightMetric::JobDurationP95.default_signal_kind(),
            crate::types::insights::InsightSignalKind::Ci
        );
        assert!(crate::types::insights::ThresholdRatio::try_new(0.0).is_err());
        assert!(crate::types::insights::ThresholdRatio::try_new(1.1).is_err());
        assert!(crate::types::insights::ThresholdRatio::try_new(0.10).is_ok());
    }

    #[test]
    fn an_option_keeps_its_ratings_and_an_older_one_has_none() {
        let low = crate::types::insights::OptionEffort::Low;
        let high = crate::types::insights::OptionEffort::High;
        let older = crate::types::insights::InsightOption::try_new(
            "Fix it".to_owned(),
            "It takes an hour.".to_owned(),
            low,
            true,
        )
        .unwrap();
        let ratings = crate::types::insights::OptionRatings { impact: high, scope: low, risk: low };
        let rated = older.clone().rated(ratings);
        for option in [older, rated] {
            let options =
                crate::types::insights::InsightOptions::try_new(vec![option.clone()]).unwrap();
            let read = crate::types::insights::InsightOptions::from_json(&options.to_json());
            assert_eq!(read.unwrap().as_slice(), [option]);
        }
        let mut raw = serde_json::json!([{
            "title": "Fix it", "tradeoffs": "Fast", "effort": "low", "recommended": true,
        }]);
        let old = crate::types::insights::InsightOptions::from_json(&raw).unwrap();
        assert_eq!(old.as_slice()[0].ratings(), None);
        for (impact, scope, risk) in [("high", "low", "huge"), ("high", "low", "")] {
            raw[0]["impact"] = impact.into();
            raw[0]["scope"] = scope.into();
            raw[0]["risk"] = risk.into();
            assert!(crate::types::insights::InsightOptions::from_json(&raw).is_err());
        }
        raw[0]["risk"] = serde_json::Value::Null;
        assert!(crate::types::insights::InsightOptions::from_json(&raw).is_err());
    }

    #[test]
    fn option_and_evidence_reject_corrupt_fields() {
        let bad_recommended = serde_json::json!([{
            "title": "Fix it",
            "tradeoffs": "Fast",
            "effort": "low",
            "recommended": "yes"
        }]);
        assert!(crate::types::insights::InsightOptions::from_json(&bad_recommended).is_err());

        let valid_option = crate::types::insights::InsightOption::try_new(
            "Fix root cause".to_owned(),
            "Permanent fix".to_owned(),
            crate::types::insights::OptionEffort::Low,
            true,
        )
        .unwrap();
        assert_eq!(valid_option.as_insight_title().as_str(), "Fix root cause");

        let bad_link = crate::types::insights::InsightEvidence::try_new(
            crate::types::insights::InsightEvidenceInput {
                summary: "ok".to_owned(),
                link: Some("javascript:alert(1)".to_owned()),
                ..Default::default()
            },
        );
        assert!(bad_link.is_err());

        let bad_query = crate::types::insights::InsightEvidence::try_new(
            crate::types::insights::InsightEvidenceInput {
                summary: "ok".to_owned(),
                query: Some("cargo\rclippy".to_owned()),
                ..Default::default()
            },
        );
        assert!(bad_query.is_err());
    }
}
