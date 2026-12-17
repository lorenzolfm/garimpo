pub const KUBERNETES_NAMESPACE_BYTES_MAX: usize = 63;
pub const OBSERVABILITY_SERVICE_NAME_BYTES_MAX: usize = 128;
pub const OBSERVABILITY_SERVICE_NAMES_MAX: usize = 32;
pub const OBSERVABILITY_LOKI_SELECTOR_BYTES_MAX: usize = 1_024;
pub const OBSERVABILITY_PROBE_QUERY_BYTES_MAX: usize = 4_096;
pub const OBSERVABILITY_WINDOW_SECONDS_MIN: i32 = 60;
pub const OBSERVABILITY_WINDOW_SECONDS_MAX: i32 = 86_400;
pub const OBSERVABILITY_WINDOW_SECONDS_DEFAULT: i32 = 3_600;
pub const PROJECT_PROBES_MAX: usize = 64;

const _: () = assert!(KUBERNETES_NAMESPACE_BYTES_MAX == 63);
const _: () = assert!(OBSERVABILITY_SERVICE_NAME_BYTES_MAX == 128);
const _: () = assert!(OBSERVABILITY_SERVICE_NAMES_MAX == 32);
const _: () = assert!(OBSERVABILITY_LOKI_SELECTOR_BYTES_MAX == 1_024);
const _: () = assert!(OBSERVABILITY_PROBE_QUERY_BYTES_MAX == 4_096);
const _: () = assert!(OBSERVABILITY_WINDOW_SECONDS_MIN >= 60);
const _: () = assert!(OBSERVABILITY_WINDOW_SECONDS_MIN <= OBSERVABILITY_WINDOW_SECONDS_DEFAULT);
const _: () = assert!(OBSERVABILITY_WINDOW_SECONDS_DEFAULT <= OBSERVABILITY_WINDOW_SECONDS_MAX);
const _: () = assert!(PROJECT_PROBES_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservabilityValueError(&'static str);

impl ObservabilityValueError {
    #[must_use]
    pub const fn new(message: &'static str) -> Self {
        Self(message)
    }
}

impl std::fmt::Display for ObservabilityValueError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for ObservabilityValueError {}

crate::types::ci::sql_enum! {
    pub ProjectProbeKind
        as crate::schema::sql_types::ProjectProbeKind, "project_probe_kind"
    {
        Metrics => "metrics",
        Logs => "logs",
        Traces => "traces",
    }
}

impl ProjectProbeKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.label()
    }

    #[must_use]
    pub const fn default_datasource_uid(self) -> ObservabilityDatasourceUid {
        match self {
            Self::Metrics => ObservabilityDatasourceUid::Mimir,
            Self::Logs => ObservabilityDatasourceUid::Loki,
            Self::Traces => ObservabilityDatasourceUid::Tempo,
        }
    }

    #[must_use]
    pub const fn allows_datasource(self, uid: ObservabilityDatasourceUid) -> bool {
        matches!(
            (self, uid),
            (Self::Metrics, ObservabilityDatasourceUid::Mimir)
                | (Self::Logs, ObservabilityDatasourceUid::Loki)
                | (
                    Self::Traces,
                    ObservabilityDatasourceUid::Tempo | ObservabilityDatasourceUid::Mimir
                )
        )
    }

    #[must_use]
    pub const fn allows_threshold(self) -> bool {
        matches!(self, Self::Metrics | Self::Traces)
    }
}

impl std::str::FromStr for ProjectProbeKind {
    type Err = ObservabilityValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "metrics" => Ok(Self::Metrics),
            "logs" => Ok(Self::Logs),
            "traces" => Ok(Self::Traces),
            _ => Err(ObservabilityValueError("kind must be 'metrics', 'logs', or 'traces'")),
        }
    }
}

crate::types::ci::sql_enum! {
    pub ObservabilityDatasourceUid
        as crate::schema::sql_types::ObservabilityDatasourceUid, "observability_datasource_uid"
    {
        Mimir => "mimir",
        Loki => "loki",
        Tempo => "tempo",
    }
}

impl ObservabilityDatasourceUid {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.label()
    }
}

impl std::str::FromStr for ObservabilityDatasourceUid {
    type Err = ObservabilityValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "mimir" => Ok(Self::Mimir),
            "loki" => Ok(Self::Loki),
            "tempo" => Ok(Self::Tempo),
            _ => Err(ObservabilityValueError("datasource_uid must be 'mimir', 'loki', or 'tempo'")),
        }
    }
}

crate::types::ci::sql_enum! {
    pub ProbeThresholdComparator
        as crate::schema::sql_types::ProbeThresholdComparator, "probe_threshold_comparator"
    {
        Gt => "gt",
        Gte => "gte",
        Lt => "lt",
        Lte => "lte",
    }
}

impl ProbeThresholdComparator {
    #[must_use]
    pub const fn as_symbol(self) -> &'static str {
        match self {
            Self::Gt => ">",
            Self::Gte => ">=",
            Self::Lt => "<",
            Self::Lte => "<=",
        }
    }

    pub fn parse_input(raw: &str) -> Result<Self, ObservabilityValueError> {
        match raw.trim() {
            ">" | "gt" => Ok(Self::Gt),
            ">=" | "gte" => Ok(Self::Gte),
            "<" | "lt" => Ok(Self::Lt),
            "<=" | "lte" => Ok(Self::Lte),
            _ => Err(ObservabilityValueError(
                "comparator must be one of '>', '>=', '<', '<=', 'gt', 'gte', 'lt', or 'lte'",
            )),
        }
    }
}

crate::types::ci::sql_enum! {
    pub ProjectProbeSeverity
        as crate::schema::sql_types::ProjectProbeSeverity, "project_probe_severity"
    {
        Info => "info",
        Warning => "warning",
        High => "high",
        Critical => "critical",
    }
}

impl ProjectProbeSeverity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.label()
    }
}

impl std::str::FromStr for ProjectProbeSeverity {
    type Err = ObservabilityValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "info" => Ok(Self::Info),
            "warning" => Ok(Self::Warning),
            "high" => Ok(Self::High),
            "critical" => Ok(Self::Critical),
            _ => Err(ObservabilityValueError(
                "severity must be 'info', 'warning', 'high', or 'critical'",
            )),
        }
    }
}

macro_rules! observability_text_domain {
    ($name:ident as $sql:ty, $validate:ident) => {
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
        #[diesel(sql_type = $sql)]
        pub struct $name(String);

        impl $name {
            pub fn parse(raw: String) -> Result<Self, ObservabilityValueError> {
                $validate(&raw)?;
                Ok(Self(raw))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            #[must_use]
            pub fn into_string(self) -> String {
                self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl std::str::FromStr for $name {
            type Err = ObservabilityValueError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::parse(text.to_owned())
            }
        }

        impl diesel::serialize::ToSql<$sql, diesel::pg::Pg> for $name {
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

        impl diesel::deserialize::FromSql<$sql, diesel::pg::Pg> for $name {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text: String = diesel::deserialize::FromSql::<
                    diesel::sql_types::Text,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                Self::parse(text).map_err(Into::into)
            }
        }
    };
}

fn validate_kubernetes_namespace(value: &str) -> Result<(), ObservabilityValueError> {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > KUBERNETES_NAMESPACE_BYTES_MAX {
        return Err(ObservabilityValueError(
            "namespace must be 1..=63 lowercase alphanumeric or '-' characters",
        ));
    }
    let valid_edge = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    if !valid_edge(bytes[0]) || !valid_edge(bytes[bytes.len() - 1]) {
        return Err(ObservabilityValueError(
            "namespace must start and end with a lowercase ASCII letter or digit",
        ));
    }
    if !bytes.iter().all(|byte| valid_edge(*byte) || *byte == b'-') {
        return Err(ObservabilityValueError(
            "namespace holds only lowercase ASCII letters, digits, and '-'",
        ));
    }
    Ok(())
}

fn validate_service_name(value: &str) -> Result<(), ObservabilityValueError> {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > OBSERVABILITY_SERVICE_NAME_BYTES_MAX {
        return Err(ObservabilityValueError("service name must be 1..=128 bytes"));
    }
    let valid_edge = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    if !valid_edge(bytes[0]) || !valid_edge(bytes[bytes.len() - 1]) {
        return Err(ObservabilityValueError(
            "service name must start and end with a lowercase ASCII letter or digit",
        ));
    }
    if !bytes.iter().all(|byte| valid_edge(*byte) || matches!(byte, b'.' | b'_' | b'-')) {
        return Err(ObservabilityValueError(
            "service name holds only lowercase ASCII letters, digits, '.', '_', and '-'",
        ));
    }
    Ok(())
}

fn validate_loki_selector(value: &str) -> Result<(), ObservabilityValueError> {
    if value.is_empty() || value.len() > OBSERVABILITY_LOKI_SELECTOR_BYTES_MAX {
        return Err(ObservabilityValueError("loki_selector must be 1..=1024 bytes"));
    }
    if value.trim() != value {
        return Err(ObservabilityValueError(
            "loki_selector must not have leading or trailing whitespace",
        ));
    }
    if value.bytes().any(|byte| byte <= 0x1f || byte == 0x7f) {
        return Err(ObservabilityValueError("loki_selector must not contain control characters"));
    }
    if !value.starts_with('{') || !value.ends_with('}') || value == "{}" {
        return Err(ObservabilityValueError(
            "loki_selector must be a non-empty LogQL stream selector wrapped in '{...}'",
        ));
    }
    if value[1..value.len() - 1].trim().is_empty() {
        return Err(ObservabilityValueError("loki_selector must contain at least one matcher"));
    }
    Ok(())
}

fn validate_probe_query(value: &str) -> Result<(), ObservabilityValueError> {
    if value.is_empty() || value.len() > OBSERVABILITY_PROBE_QUERY_BYTES_MAX {
        return Err(ObservabilityValueError("query must be 1..=4096 bytes"));
    }
    if value.trim() != value {
        return Err(ObservabilityValueError("query must not have leading or trailing whitespace"));
    }
    if value.bytes().any(|byte| (byte <= 0x1f && byte != b'\t' && byte != b'\n') || byte == 0x7f) {
        return Err(ObservabilityValueError(
            "query must not contain control characters other than newline and tab",
        ));
    }
    Ok(())
}

observability_text_domain!(
    KubernetesNamespace as crate::schema::sql_types::KubernetesNamespace,
    validate_kubernetes_namespace
);
observability_text_domain!(
    ObservabilityServiceName as crate::schema::sql_types::ObservabilityServiceName,
    validate_service_name
);
observability_text_domain!(
    ObservabilityLokiSelector as crate::schema::sql_types::ObservabilityLokiSelector,
    validate_loki_selector
);
observability_text_domain!(
    ObservabilityProbeQuery as crate::schema::sql_types::ObservabilityProbeQuery,
    validate_probe_query
);

impl ObservabilityLokiSelector {
    pub fn parse_trimmed(raw: &str) -> Result<Self, ObservabilityValueError> {
        Self::parse(raw.trim().to_owned())
    }
}

impl ObservabilityProbeQuery {
    pub fn parse_trimmed(raw: &str) -> Result<Self, ObservabilityValueError> {
        Self::parse(raw.trim().to_owned())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservabilityServiceNames(Vec<ObservabilityServiceName>);

impl ObservabilityServiceNames {
    pub fn try_new(names: Vec<ObservabilityServiceName>) -> Result<Self, ObservabilityValueError> {
        if names.len() > OBSERVABILITY_SERVICE_NAMES_MAX {
            return Err(ObservabilityValueError("service_names may hold at most 32 entries"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for name in &names {
            if !seen.insert(name.as_str()) {
                return Err(ObservabilityValueError("service_names must not contain duplicates"));
            }
        }
        assert!(names.len() <= OBSERVABILITY_SERVICE_NAMES_MAX);
        Ok(Self(names))
    }

    pub fn parse_list<I, S>(items: I) -> Result<Self, ObservabilityValueError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut parsed = Vec::new();
        for raw in items {
            if parsed.len() >= OBSERVABILITY_SERVICE_NAMES_MAX {
                return Err(ObservabilityValueError("service_names may hold at most 32 entries"));
            }
            let item = raw.as_ref().trim().parse::<ObservabilityServiceName>()?;
            parsed.push(item);
        }
        Self::try_new(parsed)
    }

    #[must_use]
    pub fn as_slice(&self) -> &[ObservabilityServiceName] {
        &self.0
    }

    #[must_use]
    pub fn to_sql_array(&self) -> Vec<Option<String>> {
        self.0.iter().map(|name| Some(name.as_str().to_owned())).collect()
    }
}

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
#[diesel(sql_type = crate::schema::sql_types::ObservabilityWindowSeconds)]
pub struct ObservabilityWindowSeconds(i32);

impl ObservabilityWindowSeconds {
    pub const DEFAULT: Self = Self(OBSERVABILITY_WINDOW_SECONDS_DEFAULT);

    pub const fn new(seconds: i32) -> Result<Self, ObservabilityValueError> {
        if seconds < OBSERVABILITY_WINDOW_SECONDS_MIN || seconds > OBSERVABILITY_WINDOW_SECONDS_MAX
        {
            return Err(ObservabilityValueError(
                "window_seconds must be within 60..=86400 (1 minute to 24 hours)",
            ));
        }
        Ok(Self(seconds))
    }

    #[must_use]
    pub const fn get(self) -> i32 {
        self.0
    }

    #[must_use]
    pub const fn window_minutes(self) -> u32 {
        assert!(self.0 >= OBSERVABILITY_WINDOW_SECONDS_MIN);
        let minutes = self.0 / 60;
        assert!(minutes >= 1);
        minutes.cast_unsigned()
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::ObservabilityWindowSeconds, diesel::pg::Pg>
    for ObservabilityWindowSeconds
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Integer, diesel::pg::Pg>::to_sql(
            &self.0,
            &mut out.reborrow(),
        )
    }
}

impl
    diesel::deserialize::FromSql<
        crate::schema::sql_types::ObservabilityWindowSeconds,
        diesel::pg::Pg,
    > for ObservabilityWindowSeconds
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let value: i32 =
            diesel::deserialize::FromSql::<diesel::sql_types::Integer, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::new(value).map_err(Into::into)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeThreshold {
    comparator: ProbeThresholdComparator,
    value: f64,
}

impl ProbeThreshold {
    pub fn try_new(
        comparator: ProbeThresholdComparator,
        value: f64,
    ) -> Result<Self, ObservabilityValueError> {
        if !value.is_finite() {
            return Err(ObservabilityValueError("threshold value must be finite"));
        }
        let normalized = if value == 0.0 { 0.0 } else { value };
        assert!(normalized.is_finite());
        Ok(Self { comparator, value: normalized })
    }

    #[must_use]
    pub const fn comparator(self) -> ProbeThresholdComparator {
        self.comparator
    }

    #[must_use]
    pub const fn value(self) -> f64 {
        self.value
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceProbeDatasource {
    Tempo,
    Mimir,
}

impl TraceProbeDatasource {
    #[must_use]
    pub const fn as_datasource_uid(self) -> ObservabilityDatasourceUid {
        match self {
            Self::Tempo => ObservabilityDatasourceUid::Tempo,
            Self::Mimir => ObservabilityDatasourceUid::Mimir,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProbeExecutionSpec {
    Metrics { threshold: Option<ProbeThreshold> },
    Logs,
    Traces { datasource: TraceProbeDatasource, threshold: Option<ProbeThreshold> },
}

impl ProbeExecutionSpec {
    pub const fn try_new(
        kind: ProjectProbeKind,
        datasource_uid: ObservabilityDatasourceUid,
        threshold: Option<ProbeThreshold>,
    ) -> Result<Self, ObservabilityValueError> {
        match (kind, datasource_uid, threshold) {
            (ProjectProbeKind::Metrics, ObservabilityDatasourceUid::Mimir, threshold) => {
                Ok(Self::Metrics { threshold })
            },
            (ProjectProbeKind::Metrics, _, _) => {
                Err(ObservabilityValueError("metrics probes require datasource_uid 'mimir'"))
            },
            (ProjectProbeKind::Logs, ObservabilityDatasourceUid::Loki, None) => Ok(Self::Logs),
            (ProjectProbeKind::Logs, ObservabilityDatasourceUid::Loki, Some(_)) => {
                Err(ObservabilityValueError("logs probes do not accept a numeric threshold"))
            },
            (ProjectProbeKind::Logs, _, _) => {
                Err(ObservabilityValueError("logs probes require datasource_uid 'loki'"))
            },
            (ProjectProbeKind::Traces, ObservabilityDatasourceUid::Tempo, threshold) => {
                Ok(Self::Traces { datasource: TraceProbeDatasource::Tempo, threshold })
            },
            (ProjectProbeKind::Traces, ObservabilityDatasourceUid::Mimir, threshold) => {
                Ok(Self::Traces { datasource: TraceProbeDatasource::Mimir, threshold })
            },
            (ProjectProbeKind::Traces, ObservabilityDatasourceUid::Loki, _) => Err(
                ObservabilityValueError("traces probes require datasource_uid 'tempo' or 'mimir'"),
            ),
        }
    }

    #[must_use]
    pub const fn kind(self) -> ProjectProbeKind {
        match self {
            Self::Metrics { .. } => ProjectProbeKind::Metrics,
            Self::Logs => ProjectProbeKind::Logs,
            Self::Traces { .. } => ProjectProbeKind::Traces,
        }
    }

    #[must_use]
    pub const fn datasource_uid(self) -> ObservabilityDatasourceUid {
        match self {
            Self::Metrics { .. } => ObservabilityDatasourceUid::Mimir,
            Self::Logs => ObservabilityDatasourceUid::Loki,
            Self::Traces { datasource, .. } => datasource.as_datasource_uid(),
        }
    }

    #[must_use]
    pub const fn threshold(self) -> Option<ProbeThreshold> {
        match self {
            Self::Metrics { threshold } | Self::Traces { threshold, .. } => threshold,
            Self::Logs => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedProbeSpec {
    execution: ProbeExecutionSpec,
    query: ObservabilityProbeQuery,
    window_seconds: ObservabilityWindowSeconds,
    severity: ProjectProbeSeverity,
}

impl ValidatedProbeSpec {
    pub fn try_new(
        kind: ProjectProbeKind,
        datasource_uid: ObservabilityDatasourceUid,
        query: ObservabilityProbeQuery,
        threshold: Option<ProbeThreshold>,
        window_seconds: ObservabilityWindowSeconds,
        severity: ProjectProbeSeverity,
    ) -> Result<Self, ObservabilityValueError> {
        let execution = ProbeExecutionSpec::try_new(kind, datasource_uid, threshold)?;
        Ok(Self { execution, query, window_seconds, severity })
    }

    #[must_use]
    pub const fn execution(&self) -> ProbeExecutionSpec {
        self.execution
    }

    #[must_use]
    pub const fn kind(&self) -> ProjectProbeKind {
        self.execution.kind()
    }

    #[must_use]
    pub const fn datasource_uid(&self) -> ObservabilityDatasourceUid {
        self.execution.datasource_uid()
    }

    #[must_use]
    pub const fn query(&self) -> &ObservabilityProbeQuery {
        &self.query
    }

    #[must_use]
    pub const fn threshold(&self) -> Option<ProbeThreshold> {
        self.execution.threshold()
    }

    #[must_use]
    pub const fn window_seconds(&self) -> ObservabilityWindowSeconds {
        self.window_seconds
    }

    #[must_use]
    pub const fn severity(&self) -> ProjectProbeSeverity {
        self.severity
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn observability_domain_parsers_enforce_bounds_and_syntax() {
        for good in ["default", "prod-1", "a", &"a".repeat(63)] {
            assert!(good.parse::<super::KubernetesNamespace>().is_ok(), "{good}");
        }
        for bad in ["", "Default", "-bad", "bad-", "bad_ns", "has space", &"a".repeat(64)] {
            assert!(bad.parse::<super::KubernetesNamespace>().is_err(), "{bad:?}");
        }

        for good in ["garimpo", "garimpo-web", "api.v1_main", "a"] {
            assert!(good.parse::<super::ObservabilityServiceName>().is_ok(), "{good}");
        }
        for bad in ["", "Garimpo", "-api", "api-", "api/v1", "has space", &"a".repeat(129)] {
            assert!(bad.parse::<super::ObservabilityServiceName>().is_err(), "{bad:?}");
        }

        assert!(super::ObservabilityServiceNames::parse_list(["garimpo", "garimpo-web"]).is_ok());
        assert!(super::ObservabilityServiceNames::parse_list(["garimpo", "garimpo"]).is_err());
        let too_many: Vec<String> = (0..33).map(|i| format!("svc-{i}")).collect();
        assert!(super::ObservabilityServiceNames::parse_list(too_many).is_err());

        for good in [
            r#"{namespace="default"}"#,
            r#"{namespace="default", service_name=~"garimpo|garimpo-.*"}"#,
        ] {
            assert!(super::ObservabilityLokiSelector::parse_trimmed(good).is_ok(), "{good}");
        }
        for bad in ["", "{}", "{   }", "namespace=\"default\"", "{\nnamespace=\"a\"}"] {
            assert!(super::ObservabilityLokiSelector::parse(bad.to_owned()).is_err(), "{bad:?}");
        }

        assert!(super::ObservabilityProbeQuery::parse_trimmed("  up == 0 \n").is_ok());
        assert!(super::ObservabilityProbeQuery::parse("   ".to_owned()).is_err());
        assert!(super::ObservabilityProbeQuery::parse("a\x07b".to_owned()).is_err());
        assert!(super::ObservabilityProbeQuery::parse("a".repeat(4097)).is_err());

        assert!(super::ObservabilityWindowSeconds::new(60).is_ok());
        assert!(super::ObservabilityWindowSeconds::new(86_400).is_ok());
        assert!(super::ObservabilityWindowSeconds::new(59).is_err());
        assert!(super::ObservabilityWindowSeconds::new(86_401).is_err());
    }

    #[test]
    fn probe_spec_makes_illegal_kind_datasource_and_threshold_states_unrepresentable() {
        let query =
            super::ObservabilityProbeQuery::parse_trimmed("sum(rate(http_errors[5m]))").unwrap();
        let window = super::ObservabilityWindowSeconds::DEFAULT;
        let threshold =
            super::ProbeThreshold::try_new(super::ProbeThresholdComparator::Gt, 0.05).unwrap();

        assert!(
            super::ProbeThreshold::try_new(super::ProbeThresholdComparator::Gt, f64::NAN).is_err()
        );
        assert!(
            super::ProbeThreshold::try_new(super::ProbeThresholdComparator::Gt, f64::INFINITY)
                .is_err()
        );

        assert!(
            super::ValidatedProbeSpec::try_new(
                super::ProjectProbeKind::Metrics,
                super::ObservabilityDatasourceUid::Mimir,
                query.clone(),
                Some(threshold),
                window,
                super::ProjectProbeSeverity::High,
            )
            .is_ok()
        );
        assert!(
            super::ValidatedProbeSpec::try_new(
                super::ProjectProbeKind::Metrics,
                super::ObservabilityDatasourceUid::Loki,
                query.clone(),
                Some(threshold),
                window,
                super::ProjectProbeSeverity::Warning,
            )
            .is_err()
        );
        assert!(
            super::ValidatedProbeSpec::try_new(
                super::ProjectProbeKind::Logs,
                super::ObservabilityDatasourceUid::Loki,
                query.clone(),
                Some(threshold),
                window,
                super::ProjectProbeSeverity::Warning,
            )
            .is_err()
        );
        assert!(
            super::ValidatedProbeSpec::try_new(
                super::ProjectProbeKind::Logs,
                super::ObservabilityDatasourceUid::Loki,
                query.clone(),
                None,
                window,
                super::ProjectProbeSeverity::Warning,
            )
            .is_ok()
        );
        assert!(
            super::ValidatedProbeSpec::try_new(
                super::ProjectProbeKind::Traces,
                super::ObservabilityDatasourceUid::Tempo,
                query.clone(),
                Some(threshold),
                window,
                super::ProjectProbeSeverity::Critical,
            )
            .is_ok()
        );
        assert!(
            super::ValidatedProbeSpec::try_new(
                super::ProjectProbeKind::Traces,
                super::ObservabilityDatasourceUid::Loki,
                query,
                None,
                window,
                super::ProjectProbeSeverity::Info,
            )
            .is_err()
        );
    }
}
