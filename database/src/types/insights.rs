use std::io::Write as _;

pub const INSIGHT_TITLE_BYTES_MAX: usize = 200;
pub const INSIGHT_ACTION_BYTES_MAX: usize = 1024;
pub const REFLECT_WINDOW_DAYS_DEFAULT: i16 = 7;
pub const REFLECT_WINDOW_DAYS_MAX: i16 = 365;
pub const REFLECT_MIN_RUNS_DEFAULT: i32 = 50;
pub const REFLECT_MIN_RUNS_MAX: i32 = 100_000;
pub const THRESHOLD_RATIO_DEFAULT: f64 = 0.10;

const _: () = assert!(INSIGHT_TITLE_BYTES_MAX > 0);
const _: () = assert!(INSIGHT_ACTION_BYTES_MAX > 0);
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

macro_rules! insight_sql_enum {
    (
        $name:ident as $sql:ty, $pg_name:literal {
            $($variant:ident => $label:literal),+ $(,)?
        }
    ) => {
        #[derive(
            Debug,
            Clone,
            Copy,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            diesel::expression::AsExpression,
            diesel::deserialize::FromSqlRow,
        )]
        #[diesel(sql_type = $sql)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $label),+
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = InsightValueError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|variant| variant.as_str() == text)
                    .ok_or(InsightValueError(concat!("unknown ", $pg_name, " value")))
            }
        }

        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                out.write_all(self.as_str().as_bytes())?;
                Ok(diesel::serialize::IsNull::No)
            }
        }

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text = std::str::from_utf8(bytes.as_bytes())?;
                text.parse::<Self>().map_err(Into::into)
            }
        }
    };
}

insight_sql_enum! {
    InsightMetric as crate::schema::sql_types::InsightMetric, "insight_metric" {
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
    pub const fn allows_scope_kind(self, kind: InsightScopeKind) -> bool {
        match self {
            Self::WorkerUtilisation => matches!(kind, InsightScopeKind::Machine),
            Self::RunDurationP50 | Self::RunDurationP95 => {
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
}

insight_sql_enum! {
    InsightScopeKind as crate::schema::sql_types::InsightScopeKind, "insight_scope_kind" {
        Project => "project",
        Check => "check",
        Machine => "machine",
    }
}

insight_sql_enum! {
    InsightState as crate::schema::sql_types::InsightState, "insight_state" {
        Open => "open",
        Tracking => "tracking",
        Improved => "improved",
        NoChange => "no_change",
        Worse => "worse",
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
    Check(crate::types::ci::JobName),
    Machine(crate::types::ci::WorkerName),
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
                let name = crate::types::ci::JobName::parse(raw.into_string())
                    .map_err(|_| InsightValueError("invalid check name in insight scope"))?;
                Ok(Self::Check(name))
            },
            (InsightScopeKind::Machine, Some(raw)) => {
                let name = crate::types::ci::WorkerName::parse(raw.into_string())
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
            let name = crate::types::ci::JobName::parse(check.to_owned())
                .map_err(|_| InsightValueError("invalid check name after 'check:'"))?;
            return Ok(Self::Check(name));
        }
        if let Some(machine) = text.strip_prefix("machine:") {
            let name = crate::types::ci::WorkerName::parse(machine.to_owned())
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
        let normalized = if value == 0.0 { 0.0 } else { value };
        assert!(normalized.is_finite());
        assert!(normalized >= 0.0);
        if metric.is_ratio() {
            assert!(normalized <= 1.0);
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
            Self::Tracking { .. } => InsightState::Tracking,
            Self::Improved { .. } => InsightState::Improved,
            Self::NoChange { .. } => InsightState::NoChange,
            Self::Worse { .. } => InsightState::Worse,
        }
    }

    #[must_use]
    pub const fn github_issue_number(&self) -> Option<crate::types::PositiveInteger> {
        match *self {
            Self::Open { github_issue_number } => github_issue_number,
            Self::Tracking { github_issue_number, .. }
            | Self::Improved { github_issue_number, .. }
            | Self::NoChange { github_issue_number, .. }
            | Self::Worse { github_issue_number, .. } => Some(github_issue_number),
        }
    }

    #[must_use]
    pub const fn tracking_started_at(&self) -> Option<time::OffsetDateTime> {
        match *self {
            Self::Open { .. } => None,
            Self::Tracking { tracking_started_at, .. }
            | Self::Improved { tracking_started_at, .. }
            | Self::NoChange { tracking_started_at, .. }
            | Self::Worse { tracking_started_at, .. } => Some(tracking_started_at),
        }
    }

    #[must_use]
    pub const fn evaluation(&self) -> Option<&InsightEvaluation> {
        match self {
            Self::Open { .. } | Self::Tracking { .. } => None,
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
        assert!(crate::types::insights::ThresholdRatio::try_new(0.0).is_err());
        assert!(crate::types::insights::ThresholdRatio::try_new(1.1).is_err());
        assert!(crate::types::insights::ThresholdRatio::try_new(0.10).is_ok());
    }
}
