pub const CONFIG_BYTES_MAX: usize = 262_144;
pub const PROBES_MAX: usize = 64;
pub const ROUTES_MAX: usize = 64;
pub const MUTES_MAX: usize = 256;
pub const SUBJECT_PATTERNS_MAX: usize = 64;
pub const SHARED_SERVICES_MAX: usize = 32;
pub const SHARED_NAME_MAX_CHARS: usize = 48;
pub const KUBERNETES_NAME_MAX_LEN: usize = 63;
pub const LABELS_PER_ROUTE_MAX: usize = 8;
pub const IDENTITY_LABELS_MAX: usize = 16;
pub const MATCHERS_MAX: usize = 16;
pub const LEVELS_MAX: usize = 8;
pub const PROBE_NAME_MAX_LEN: usize = 64;
pub const DATASOURCE_UID_MAX_LEN: usize = 40;
pub const LABEL_NAME_MAX_LEN: usize = 128;
pub const QUERY_MAX_LEN: usize = 4_096;
pub const GITHUB_LABEL_MAX_CHARS: usize = 50;
pub const REPO_OWNER_MAX_LEN: usize = 39;
pub const REPO_NAME_MAX_LEN: usize = 100;
pub const URL_MAX_LEN: usize = 512;
pub const RUNBOOK_MAX_CHARS: usize = 1_024;
pub const REASON_MAX_CHARS: usize = 256;
pub const MATCHER_VALUE_MAX_LEN: usize = 256;
pub const EXCLUDED_VALUES_MAX: usize = 64;
pub const EXCLUDED_LINES_MAX: usize = 32;
pub const EXCLUDED_LINE_MIN_LEN: usize = 3;
pub const EXCLUDED_LINE_MAX_LEN: usize = 256;
pub const SUGGESTIONS_PER_HOUR_MAX: u32 = 50;
pub const SUGGESTIONS_PER_DAY_MAX: u32 = 200;
pub const SLOW_WINDOW_MINUTES_MIN: u32 = 60;
pub const MODEL_CALLS_PER_DAY_MAX: u32 = 200;
pub const RECURRENCE_HOURS_MIN: u32 = 1;
pub const RECURRENCE_HOURS_MAX: u32 = 24 * 30;
pub const QUIET_HOURS_MIN: u32 = 1;
pub const QUIET_HOURS_MAX: u32 = 24 * 30;
pub const WITHDRAW_HOURS_MIN: u32 = 1;
pub const WITHDRAW_HOURS_MAX: u32 = 24;
pub const DEFAULT_WITHDRAW_HOURS: u32 = 1;
pub const WINDOW_MINUTES_MIN: u32 = 1;
pub const WINDOW_MINUTES_MAX: u32 = 24 * 60;
pub const BASELINE_OFFSET_HOURS_MIN: u32 = 1;
pub const BASELINE_OFFSET_HOURS_MAX: u32 = 24 * 7;
pub const MIN_COUNT_MAX: u32 = 1_000_000_000;
pub const SPIKE_RATIO_MIN: f64 = 1.0;
pub const SPIKE_RATIO_MAX: f64 = 1_000.0;
pub const SAMPLE_LINES_MAX: u32 = 1_000;
pub const ACTIVE_MINUTES_MAX: u32 = 7 * 24 * 60;
pub const LOG_TEMPLATES_MAX: u32 = 20;

const DEFAULT_SUGGESTIONS_PER_HOUR: u32 = 5;
const DEFAULT_SUGGESTIONS_PER_DAY: u32 = 20;
const DEFAULT_SUGGESTIONS_PER_REPO_PER_HOUR: u32 = 3;
const DEFAULT_SUGGESTIONS_PER_REPO_PER_DAY: u32 = 10;
const DEFAULT_MODEL_CALLS_PER_DAY: u32 = 20;
const DEFAULT_RECURRENCE_HOURS: u32 = 24;
const DEFAULT_QUIET_HOURS: u32 = 24;
const DEFAULT_WINDOW_MINUTES: u32 = 60;
const DEFAULT_BASELINE_OFFSET_HOURS: u32 = 24;
const DEFAULT_MIN_COUNT: u32 = 20;
const DEFAULT_SPIKE_RATIO: f64 = 4.0;
const DEFAULT_SAMPLE_LINES: u32 = 200;
const DEFAULT_LOG_TEMPLATES: u32 = 5;
const DEFAULT_SUBJECT_LABEL: &str = "service_name";
const DEFAULT_LEVELS: [&str; 3] = ["error", "critical", "fatal"];
const DEFAULT_ALERT_SUBJECT_LABELS: [&str; 5] =
    ["service_name", "app", "job", "namespace", "alertname"];
const DEFAULT_ALERT_IDENTITY_LABELS: [&str; 1] = ["alertname"];

const _: () = assert!(DEFAULT_SUGGESTIONS_PER_REPO_PER_HOUR <= DEFAULT_SUGGESTIONS_PER_HOUR);
const _: () = assert!(DEFAULT_SUGGESTIONS_PER_REPO_PER_DAY <= DEFAULT_SUGGESTIONS_PER_DAY);
const _: () = assert!(DEFAULT_SUGGESTIONS_PER_HOUR <= SUGGESTIONS_PER_HOUR_MAX);
const _: () = assert!(DEFAULT_SUGGESTIONS_PER_DAY <= SUGGESTIONS_PER_DAY_MAX);
const _: () = assert!(DEFAULT_MODEL_CALLS_PER_DAY <= MODEL_CALLS_PER_DAY_MAX);
const _: () = assert!(DEFAULT_WITHDRAW_HOURS >= WITHDRAW_HOURS_MIN);
const _: () = assert!(DEFAULT_WITHDRAW_HOURS <= WITHDRAW_HOURS_MAX);
const _: () = assert!(DEFAULT_SAMPLE_LINES <= SAMPLE_LINES_MAX);
const _: () = assert!(DEFAULT_LOG_TEMPLATES <= LOG_TEMPLATES_MAX);
const _: () = assert!(DEFAULT_LEVELS.len() <= LEVELS_MAX);
const _: () = assert!(DEFAULT_ALERT_SUBJECT_LABELS.len() <= IDENTITY_LABELS_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    errors: Vec<ValidationError>,
}

impl ParseError {
    fn new(errors: Vec<ValidationError>) -> Self {
        assert!(!errors.is_empty(), "a parse error holds at least one validation error");
        Self { errors }
    }

    #[must_use]
    pub fn errors(&self) -> &[ValidationError] {
        &self.errors
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, error) in self.errors.iter().enumerate() {
            if index > 0 {
                formatter.write_str("; ")?;
            }
            std::fmt::Display::fmt(error, formatter)?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    TooLarge { bytes: usize, max: usize },
    Syntax { message: String },
    Invalid { path: String, reason: &'static str },
    OutOfBounds { path: String, value: String, min: String, max: String },
    Duplicate { path: String, value: String },
    TooMany { path: String, count: usize, max: usize },
    NoProbes,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { bytes, max } => {
                write!(formatter, "sentinel.toml is {bytes} bytes, more than {max}")
            },
            Self::Syntax { message } => write!(formatter, "invalid sentinel.toml: {message}"),
            Self::Invalid { path, reason } => write!(formatter, "{path}: {reason}"),
            Self::OutOfBounds { path, value, min, max } => {
                write!(formatter, "{path}: {value} is outside {min}..={max}")
            },
            Self::Duplicate { path, value } => write!(formatter, "{path}: {value:?} is repeated"),
            Self::TooMany { path, count, max } => {
                write!(formatter, "{path}: {count} entries, more than {max}")
            },
            Self::NoProbes => formatter.write_str("sentinel.toml declares no probe"),
        }
    }
}

impl std::error::Error for ValidationError {}

pub fn parse(input: &str) -> Result<Config, ParseError> {
    if input.len() > CONFIG_BYTES_MAX {
        return Err(ParseError::new(vec![ValidationError::TooLarge {
            bytes: input.len(),
            max: CONFIG_BYTES_MAX,
        }]));
    }
    let raw: RawConfig = toml::from_str(input).map_err(|error| {
        ParseError::new(vec![ValidationError::Syntax { message: error.to_string() }])
    })?;
    let mut errors = Errors::default();
    let config = errors.config(raw);
    match config {
        Some(config) if errors.list.is_empty() => {
            assert!(config.probe_count() > 0);
            Ok(config)
        },
        _ => Err(ParseError::new(errors.list)),
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Config {
    pub(crate) policy: Policy,
    pub(crate) routes: Vec<Route>,
    pub(crate) metric_probes: Vec<MetricProbe>,
    pub(crate) log_probes: Vec<LogProbe>,
    pub(crate) alert_probes: Vec<AlertProbe>,
    pub(crate) shared_services: Vec<SharedService>,
    test_probes: Vec<TestProbe>,
    pub(crate) mutes: Vec<Mute>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SharedService {
    name: String,
    namespace: String,
    workload: String,
    used_by: Vec<SubjectPattern>,
}

impl SharedService {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    #[must_use]
    pub fn workload(&self) -> &str {
        &self.workload
    }

    #[must_use]
    pub fn is_used_by(&self, app: &str) -> bool {
        self.used_by.iter().any(|pattern| pattern.matches(app))
    }
}

fn kubernetes_name(name: String) -> Result<String, &'static str> {
    let is_plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    if name.is_empty() || name.len() > KUBERNETES_NAME_MAX_LEN || !name.bytes().all(is_plain) {
        return Err("a name in the cluster is 1..=63 lowercase letters, digits and '-'");
    }
    Ok(name)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TestProbe {
    pub(crate) name: ProbeName,
    pub(crate) project: String,
    consecutive_failures: std::num::NonZeroU16,
}

impl TestProbe {
    #[must_use]
    pub const fn name(&self) -> &ProbeName {
        &self.name
    }

    #[must_use]
    pub fn project(&self) -> &str {
        &self.project
    }

    #[must_use]
    pub const fn consecutive_failures(&self) -> std::num::NonZeroU16 {
        self.consecutive_failures
    }
}

impl Config {
    #[must_use]
    pub fn with_console_url(mut self, url: ConsoleUrl) -> Self {
        self.policy.console_url = Some(url);
        self
    }

    #[must_use]
    pub fn with_changes(&self, changes: &[crate::learn::Change]) -> Self {
        let mut tuned = self.clone();
        for change in changes {
            tuned.apply(change);
        }
        tuned
    }

    fn apply(&mut self, change: &crate::learn::Change) {
        let mute = |target| Mute { target, reason: change.to_string(), accepted: true };
        match change {
            crate::learn::Change::MuteFinding { fingerprint } => {
                self.mutes.push(mute(MuteTarget::Fingerprint {
                    fingerprint: *fingerprint,
                    probe: None,
                    subject: None,
                }));
            },
            crate::learn::Change::MuteProbe { probe, subject } => {
                let subject = match subject {
                    Some(subject) => match SubjectPattern::literal(subject) {
                        Some(pattern) => Some(pattern),
                        None => return,
                    },
                    None => None,
                };
                self.mutes.push(mute(MuteTarget::Probe { probe: probe.clone(), subject }));
            },
            crate::learn::Change::Threshold { probe, project: None, dial, to, .. } => {
                if let Some(current) = self.dial(probe)
                    && current.moves(change)
                {
                    self.set_dial(probe, *dial, *to);
                }
            },
            crate::learn::Change::AddTestProbe { name, project, consecutive_failures } => {
                let taken = self.probe_names().any(|declared| declared == name)
                    || self.test_probes.iter().any(|probe| probe.project == *project);
                if !taken {
                    self.test_probes.push(TestProbe {
                        name: name.clone(),
                        project: project.clone(),
                        consecutive_failures: *consecutive_failures,
                    });
                }
            },
            crate::learn::Change::Threshold { project: Some(_), .. }
            | crate::learn::Change::CapSeverity { .. }
            | crate::learn::Change::RaiseSeverity { .. }
            | crate::learn::Change::Snooze { .. } => {},
        }
    }

    pub fn probe_names(&self) -> impl Iterator<Item = &ProbeName> {
        let metrics = self.metric_probes.iter().map(|probe| &probe.name);
        let logs = self.log_probes.iter().map(|probe| &probe.name);
        let alerts = self.alert_probes.iter().map(|probe| &probe.name);
        let tests = self.test_probes.iter().map(|probe| &probe.name);
        metrics.chain(logs).chain(alerts).chain(tests)
    }

    #[must_use]
    pub fn dial(&self, name: &ProbeName) -> Option<crate::learn::Setting> {
        let metric = self.metric_probes.iter().find(|probe| probe.name == *name).map(|probe| {
            crate::learn::Setting {
                dial: crate::learn::Dial::Threshold,
                comparison: probe.comparison,
                value: probe.threshold,
            }
        });
        let log = || {
            self.log_probes.iter().find(|probe| probe.name == *name).map(|probe| {
                crate::learn::Setting {
                    dial: crate::learn::Dial::MinCount,
                    comparison: Comparison::AtLeast,
                    value: f64::from(probe.min_count),
                }
            })
        };
        let alert = || {
            self.alert_probes.iter().find(|probe| probe.name == *name).map(|probe| {
                crate::learn::Setting {
                    dial: crate::learn::Dial::MinActiveMinutes,
                    comparison: Comparison::AtLeast,
                    value: f64::from(probe.min_active_minutes),
                }
            })
        };
        metric.or_else(log).or_else(alert)
    }

    #[must_use]
    pub fn alert_is_old_enough(
        &self,
        finding: &crate::finding::Finding,
        now: time::OffsetDateTime,
    ) -> bool {
        if finding.alert().is_none() {
            return true;
        }
        let Some(setting) = self.dial(finding.probe()) else { return true };
        finding
            .evidence()
            .observed(now)
            .is_none_or(|minutes| setting.comparison.breaches(minutes, setting.value))
    }

    fn set_dial(&mut self, name: &ProbeName, dial: crate::learn::Dial, value: f64) {
        match dial {
            crate::learn::Dial::Threshold => {
                for probe in self.metric_probes.iter_mut().filter(|probe| probe.name == *name) {
                    probe.threshold = value;
                }
            },
            crate::learn::Dial::MinCount => {
                for probe in self.log_probes.iter_mut().filter(|probe| probe.name == *name) {
                    probe.min_count = whole(value).unwrap_or(probe.min_count);
                }
            },
            crate::learn::Dial::MinActiveMinutes => {
                for probe in self.alert_probes.iter_mut().filter(|probe| probe.name == *name) {
                    probe.min_active_minutes = whole(value).unwrap_or(probe.min_active_minutes);
                }
            },
        }
    }

    #[must_use]
    pub fn test_probes(&self) -> &[TestProbe] {
        &self.test_probes
    }

    #[must_use]
    pub fn route_finding<'a>(&'a self, finding: &'a crate::finding::Finding) -> ResolvedRoute<'a> {
        if let Some(repo) = finding.project_repo() {
            return ResolvedRoute { repo, labels: &[], evidence: self.evidence_for_repo(repo) };
        }
        self.route_for(finding.subject())
    }

    #[must_use]
    pub const fn policy(&self) -> &Policy {
        &self.policy
    }

    #[must_use]
    pub fn routes(&self) -> &[Route] {
        &self.routes
    }

    #[must_use]
    pub fn cluster_datasource(&self) -> Option<&DatasourceUid> {
        if let Some(uid) = &self.policy.cluster_datasource_uid {
            return Some(uid);
        }
        let mut uids = self
            .metric_probes
            .iter()
            .filter(|probe| probe.language() == QueryLanguage::Promql)
            .map(MetricProbe::datasource_uid);
        let first = uids.next()?;
        uids.all(|uid| uid == first).then_some(first)
    }

    #[must_use]
    pub fn metric_probes(&self) -> &[MetricProbe] {
        &self.metric_probes
    }

    #[must_use]
    pub fn log_probes(&self) -> &[LogProbe] {
        &self.log_probes
    }

    #[must_use]
    pub fn alert_probes(&self) -> &[AlertProbe] {
        &self.alert_probes
    }

    #[must_use]
    pub fn shared_services(&self) -> &[SharedService] {
        &self.shared_services
    }

    #[must_use]
    pub fn mutes(&self) -> &[Mute] {
        &self.mutes
    }

    #[must_use]
    pub fn probe_count(&self) -> usize {
        self.metric_probes.len()
            + self.log_probes.len()
            + self.alert_probes.len()
            + self.test_probes.len()
    }

    #[must_use]
    pub fn route_for(&self, subject: &crate::finding::Subject) -> ResolvedRoute<'_> {
        for route in &self.routes {
            if route.matches(subject) {
                return ResolvedRoute {
                    repo: &route.repo,
                    labels: &route.labels,
                    evidence: route.evidence,
                };
            }
        }
        ResolvedRoute {
            repo: &self.policy.default_repo,
            labels: &[],
            evidence: self.policy.default_evidence,
        }
    }

    #[must_use]
    pub fn evidence_for_repo(&self, repo: &Repo) -> EvidencePolicy {
        let mut matched = false;
        let mut all_raw = true;
        if self.policy.default_repo.same_repository(repo) {
            matched = true;
            all_raw &= self.policy.default_evidence == EvidencePolicy::Raw;
        }
        for route in &self.routes {
            if route.repo.same_repository(repo) {
                matched = true;
                all_raw &= route.evidence == EvidencePolicy::Raw;
            }
        }
        if matched && all_raw { EvidencePolicy::Raw } else { EvidencePolicy::Templates }
    }

    #[must_use]
    pub fn visibility_for_repo(&self, repo: &Repo) -> RepoVisibility {
        let declared: Vec<RepoVisibility> = self
            .routes
            .iter()
            .filter(|route| route.repo.same_repository(repo))
            .map(|route| route.visibility)
            .chain(
                self.policy
                    .default_repo
                    .same_repository(repo)
                    .then_some(self.policy.default_visibility),
            )
            .collect();
        let private = !declared.is_empty()
            && declared.iter().all(|visibility| *visibility == RepoVisibility::Private);
        if private { RepoVisibility::Private } else { RepoVisibility::Public }
    }

    #[must_use]
    pub fn audience(
        &self,
        finding: &crate::finding::Finding,
        repo: &Repo,
        project: Option<RepoVisibility>,
    ) -> crate::render::Audience {
        match project.unwrap_or_else(|| self.visibility_for_repo(repo)) {
            RepoVisibility::Private => crate::render::Audience::Private,
            RepoVisibility::Public => {
                let claimed = match finding.project_repo() {
                    Some(owner) => owner.same_repository(repo),
                    None => self
                        .routes
                        .iter()
                        .find(|route| route.matches(finding.subject()))
                        .is_some_and(|route| route.repo.same_repository(repo)),
                };
                if claimed {
                    crate::render::Audience::Public
                } else {
                    crate::render::Audience::PublicUnclaimed
                }
            },
        }
    }

    #[must_use]
    pub fn repos(&self) -> Vec<&Repo> {
        let mut repos: Vec<&Repo> = std::iter::once(&self.policy.default_repo)
            .chain(self.routes.iter().map(|route| &route.repo))
            .collect();
        repos.sort();
        repos.dedup();
        repos
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedRoute<'c> {
    pub repo: &'c Repo,
    pub labels: &'c [GithubLabel],
    pub evidence: EvidencePolicy,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Policy {
    pub(crate) default_repo: Repo,
    pub(crate) default_evidence: EvidencePolicy,
    pub(crate) default_visibility: RepoVisibility,
    pub(crate) grafana_url: Option<GrafanaUrl>,
    pub(crate) console_url: Option<ConsoleUrl>,
    pub(crate) min_severity: crate::finding::Severity,
    pub(crate) limits: crate::budget::Limits,
    pub(crate) max_model_calls_per_day: u32,
    pub(crate) recurrence_after_hours: u32,
    pub(crate) withdraw_after_hours: u32,
    pub(crate) quiet_after_hours: u32,
    pub(crate) close_on_quiet: bool,
    pub(crate) cluster_datasource_uid: Option<DatasourceUid>,
}

impl Policy {
    #[must_use]
    pub const fn default_repo(&self) -> &Repo {
        &self.default_repo
    }

    #[must_use]
    pub const fn default_evidence(&self) -> EvidencePolicy {
        self.default_evidence
    }

    #[must_use]
    pub const fn grafana_url(&self) -> Option<&GrafanaUrl> {
        self.grafana_url.as_ref()
    }

    #[must_use]
    pub const fn console_url(&self) -> Option<&ConsoleUrl> {
        self.console_url.as_ref()
    }

    #[must_use]
    pub const fn min_severity(&self) -> crate::finding::Severity {
        self.min_severity
    }

    #[must_use]
    pub const fn limits(&self) -> crate::budget::Limits {
        self.limits
    }

    #[must_use]
    pub const fn max_model_calls_per_day(&self) -> u32 {
        self.max_model_calls_per_day
    }

    #[must_use]
    pub fn recurrence_after(&self) -> time::Duration {
        time::Duration::hours(i64::from(self.recurrence_after_hours))
    }

    #[must_use]
    pub fn withdraw_after(&self) -> time::Duration {
        time::Duration::hours(i64::from(self.withdraw_after_hours))
    }

    #[must_use]
    pub const fn quiet_after_hours(&self) -> u32 {
        self.quiet_after_hours
    }

    #[must_use]
    pub fn quiet_after(&self) -> time::Duration {
        time::Duration::hours(i64::from(self.quiet_after_hours))
    }

    #[must_use]
    pub const fn close_on_quiet(&self) -> bool {
        self.close_on_quiet
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Route {
    pub(crate) subjects: Vec<SubjectPattern>,
    pub(crate) repo: Repo,
    pub(crate) labels: Vec<GithubLabel>,
    pub(crate) evidence: EvidencePolicy,
    pub(crate) visibility: RepoVisibility,
}

impl Route {
    #[must_use]
    pub fn matches(&self, subject: &crate::finding::Subject) -> bool {
        self.subjects.iter().any(|pattern| pattern.matches(subject.as_str()))
    }

    #[must_use]
    pub const fn visibility(&self) -> RepoVisibility {
        self.visibility
    }

    #[must_use]
    pub fn subjects(&self) -> &[SubjectPattern] {
        &self.subjects
    }

    #[must_use]
    pub const fn repo(&self) -> &Repo {
        &self.repo
    }

    #[must_use]
    pub fn labels(&self) -> &[GithubLabel] {
        &self.labels
    }

    #[must_use]
    pub const fn evidence(&self) -> EvidencePolicy {
        self.evidence
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EvidencePolicy {
    Templates,
    Raw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoVisibility {
    Public,
    Private,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Comparison {
    #[serde(rename = ">")]
    Above,
    #[serde(rename = ">=")]
    AtLeast,
    #[serde(rename = "<")]
    Below,
    #[serde(rename = "<=")]
    AtMost,
}

impl Comparison {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Above => ">",
            Self::AtLeast => ">=",
            Self::Below => "<",
            Self::AtMost => "<=",
        }
    }

    #[must_use]
    pub fn breaches(self, value: f64, threshold: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        match self {
            Self::Above => value > threshold,
            Self::AtLeast => value >= threshold,
            Self::Below => value < threshold,
            Self::AtMost => value <= threshold,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryLanguage {
    #[default]
    Promql,
    Logql,
}

impl QueryLanguage {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Promql => "promql",
            Self::Logql => "logql",
        }
    }

    #[must_use]
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde calls a skip_serializing_if predicate with a reference"
    )]
    pub(crate) const fn is_promql(&self) -> bool {
        matches!(self, Self::Promql)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct MetricProbe {
    pub(crate) name: ProbeName,
    pub(crate) datasource_uid: DatasourceUid,
    pub(crate) language: QueryLanguage,
    pub(crate) query: Query,
    pub(crate) comparison: Comparison,
    pub(crate) threshold: f64,
    pub(crate) identity_labels: Vec<LabelName>,
    pub(crate) subject_label: LabelName,
    pub(crate) severity: crate::finding::Severity,
    pub(crate) title: TitleTemplate,
    pub(crate) runbook: Option<String>,
}

impl MetricProbe {
    #[must_use]
    pub const fn name(&self) -> &ProbeName {
        &self.name
    }

    #[must_use]
    pub const fn datasource_uid(&self) -> &DatasourceUid {
        &self.datasource_uid
    }

    #[must_use]
    pub const fn language(&self) -> QueryLanguage {
        self.language
    }

    #[must_use]
    pub const fn query(&self) -> &Query {
        &self.query
    }

    #[must_use]
    pub const fn comparison(&self) -> Comparison {
        self.comparison
    }

    #[must_use]
    pub const fn threshold(&self) -> f64 {
        self.threshold
    }

    #[must_use]
    pub fn identity_labels(&self) -> &[LabelName] {
        &self.identity_labels
    }

    #[must_use]
    pub const fn subject_label(&self) -> &LabelName {
        &self.subject_label
    }

    #[must_use]
    pub const fn severity(&self) -> crate::finding::Severity {
        self.severity
    }

    #[must_use]
    pub const fn title(&self) -> &TitleTemplate {
        &self.title
    }

    #[must_use]
    pub fn runbook(&self) -> Option<&str> {
        self.runbook.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct LogProbe {
    pub(crate) name: ProbeName,
    pub(crate) datasource_uid: DatasourceUid,
    pub(crate) selector: StreamSelector,
    pub(crate) exclude: Vec<ExcludedLine>,
    pub(crate) levels: Vec<LogLevel>,
    pub(crate) subject_label: LabelName,
    pub(crate) window_minutes: u32,
    pub(crate) baseline_offset_hours: u32,
    pub(crate) min_count: u32,
    pub(crate) spike_ratio: f64,
    pub(crate) sample_lines: u32,
    pub(crate) templates: u32,
    pub(crate) severity: crate::finding::Severity,
    pub(crate) runbook: Option<String>,
}

impl LogProbe {
    #[must_use]
    pub fn for_project(
        name: ProbeName,
        datasource_uid: DatasourceUid,
        selector: StreamSelector,
        window_minutes: u32,
        severity: crate::finding::Severity,
    ) -> Self {
        let clamped_window = window_minutes.clamp(WINDOW_MINUTES_MIN, WINDOW_MINUTES_MAX);
        let levels = DEFAULT_LEVELS
            .into_iter()
            .map(|level| {
                LogLevel::parse(level)
                    .unwrap_or_else(|_| unreachable!("DEFAULT_LEVELS entries are valid"))
            })
            .collect();
        let subject_label = LabelName::parse(DEFAULT_SUBJECT_LABEL)
            .unwrap_or_else(|_| unreachable!("DEFAULT_SUBJECT_LABEL is valid"));
        Self {
            name,
            datasource_uid,
            selector,
            exclude: Vec::new(),
            levels,
            subject_label,
            window_minutes: clamped_window,
            baseline_offset_hours: DEFAULT_BASELINE_OFFSET_HOURS,
            min_count: DEFAULT_MIN_COUNT,
            spike_ratio: DEFAULT_SPIKE_RATIO,
            sample_lines: DEFAULT_SAMPLE_LINES,
            templates: DEFAULT_LOG_TEMPLATES,
            severity,
            runbook: None,
        }
    }

    #[must_use]
    pub const fn name(&self) -> &ProbeName {
        &self.name
    }

    #[must_use]
    pub const fn datasource_uid(&self) -> &DatasourceUid {
        &self.datasource_uid
    }

    #[must_use]
    pub const fn selector(&self) -> &StreamSelector {
        &self.selector
    }

    #[must_use]
    pub fn exclude(&self) -> &[ExcludedLine] {
        &self.exclude
    }

    #[must_use]
    pub fn levels(&self) -> &[LogLevel] {
        &self.levels
    }

    #[must_use]
    pub const fn subject_label(&self) -> &LabelName {
        &self.subject_label
    }

    #[must_use]
    pub const fn is_slow(&self) -> bool {
        self.window_minutes >= SLOW_WINDOW_MINUTES_MIN
    }

    #[must_use]
    pub const fn window_minutes(&self) -> u32 {
        self.window_minutes
    }

    #[must_use]
    pub const fn baseline_offset_hours(&self) -> u32 {
        self.baseline_offset_hours
    }

    #[must_use]
    pub const fn min_count(&self) -> u32 {
        self.min_count
    }

    #[must_use]
    pub const fn spike_ratio(&self) -> f64 {
        self.spike_ratio
    }

    #[must_use]
    pub const fn sample_lines(&self) -> u32 {
        self.sample_lines
    }

    #[must_use]
    pub const fn templates(&self) -> u32 {
        self.templates
    }

    #[must_use]
    pub const fn severity(&self) -> crate::finding::Severity {
        self.severity
    }

    #[must_use]
    pub fn runbook(&self) -> Option<&str> {
        self.runbook.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AlertProbe {
    pub(crate) name: ProbeName,
    pub(crate) matchers: Vec<(LabelName, String)>,
    pub(crate) exclude: Vec<(LabelName, Vec<String>)>,
    pub(crate) min_active_minutes: u32,
    pub(crate) identity_labels: Vec<LabelName>,
    pub(crate) subject_labels: Vec<LabelName>,
    pub(crate) default_severity: crate::finding::Severity,
}

impl AlertProbe {
    #[must_use]
    pub const fn name(&self) -> &ProbeName {
        &self.name
    }

    #[must_use]
    pub fn matchers(&self) -> &[(LabelName, String)] {
        &self.matchers
    }

    #[must_use]
    pub fn exclude(&self) -> &[(LabelName, Vec<String>)] {
        &self.exclude
    }

    #[must_use]
    pub fn watches(&self, labels: &std::collections::BTreeMap<String, String>) -> bool {
        let matched =
            self.matchers.iter().all(|(name, value)| labels.get(name.as_str()) == Some(value));
        let excluded = self.exclude.iter().any(|(name, values)| {
            labels.get(name.as_str()).is_some_and(|value| values.contains(value))
        });
        matched && !excluded
    }

    #[must_use]
    pub const fn min_active_minutes(&self) -> u32 {
        self.min_active_minutes
    }

    #[must_use]
    pub fn identity_labels(&self) -> &[LabelName] {
        &self.identity_labels
    }

    #[must_use]
    pub fn subject_labels(&self) -> &[LabelName] {
        &self.subject_labels
    }

    #[must_use]
    pub const fn default_severity(&self) -> crate::finding::Severity {
        self.default_severity
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub(crate) enum MuteTarget {
    Fingerprint {
        fingerprint: crate::fingerprint::Fingerprint,
        probe: Option<ProbeName>,
        subject: Option<SubjectPattern>,
    },
    Probe {
        probe: ProbeName,
        subject: Option<SubjectPattern>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Mute {
    #[serde(flatten)]
    pub(crate) target: MuteTarget,
    pub(crate) reason: String,
    #[serde(skip)]
    pub(crate) accepted: bool,
}

impl Mute {
    #[must_use]
    pub fn matches(&self, finding: &crate::finding::Finding) -> bool {
        let by_probe = matches!(self.target, MuteTarget::Probe { .. });
        if self.accepted && by_probe && finding.project_slug().is_some() {
            return false;
        }
        self.matches_parts(finding.fingerprint(), finding.probe(), finding.subject())
    }

    #[must_use]
    pub fn matches_parts(
        &self,
        fingerprint: crate::fingerprint::Fingerprint,
        probe: &ProbeName,
        subject: &crate::finding::Subject,
    ) -> bool {
        match &self.target {
            MuteTarget::Fingerprint {
                fingerprint: muted_fingerprint,
                probe: muted_probe,
                subject: muted_subject,
            } => {
                *muted_fingerprint == fingerprint
                    && muted_probe.as_ref().is_none_or(|name| name == probe)
                    && muted_subject
                        .as_ref()
                        .is_none_or(|pattern| pattern.matches(subject.as_str()))
            },
            MuteTarget::Probe { probe: muted_probe, subject: muted_subject } => {
                muted_probe == probe
                    && muted_subject
                        .as_ref()
                        .is_none_or(|pattern| pattern.matches(subject.as_str()))
            },
        }
    }

    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    #[must_use]
    pub const fn is_accepted_change(&self) -> bool {
        self.accepted
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct ProbeName(String);

pub const FLAKY_TESTS_PROBE: &str = "flaky-tests";
pub const WEEKLY_DIGEST_PROBE: &str = "weekly-digest";
const BUILT_IN_PROBES: [&str; 2] = [FLAKY_TESTS_PROBE, WEEKLY_DIGEST_PROBE];

impl<'de> serde::Deserialize<'de> for ProbeName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

impl ProbeName {
    #[must_use]
    pub fn flaky_tests() -> Self {
        Self(FLAKY_TESTS_PROBE.to_owned())
    }

    #[must_use]
    pub fn weekly_digest() -> Self {
        Self(WEEKLY_DIGEST_PROBE.to_owned())
    }

    #[must_use]
    pub fn is_built_in(&self) -> bool {
        BUILT_IN_PROBES.contains(&self.as_str())
    }

    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let bytes = value.as_bytes();
        if bytes.is_empty() || bytes.len() > PROBE_NAME_MAX_LEN {
            return Err("a probe name is 1..=64 characters");
        }
        if !bytes[0].is_ascii_lowercase() {
            return Err("a probe name starts with a lowercase letter");
        }
        if !bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        {
            return Err("a probe name holds only lowercase letters, digits and '-'");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ProbeName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct DatasourceUid(String);

impl DatasourceUid {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        if value.is_empty() || value.len() > DATASOURCE_UID_MAX_LEN {
            return Err("a datasource UID is 1..=40 characters");
        }
        if !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
            return Err("a datasource UID holds only letters, digits, '-' and '_'");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct LabelName(String);

impl LabelName {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let bytes = value.as_bytes();
        if bytes.is_empty() || bytes.len() > LABEL_NAME_MAX_LEN {
            return Err("a label name is 1..=128 characters");
        }
        if !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
            return Err("a label name starts with a letter or '_'");
        }
        if !bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_') {
            return Err("a label name holds only letters, digits and '_'");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct Query(String);

impl Query {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed.len() > QUERY_MAX_LEN {
            return Err("a query is 1..=4096 bytes");
        }
        if trimmed.chars().any(|character| character.is_control() && character != '\n') {
            return Err("a query holds no control characters but newlines");
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct StreamSelector(String);

impl StreamSelector {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let trimmed = value.trim();
        if trimmed.len() < 3 || trimmed.len() > QUERY_MAX_LEN {
            return Err("a stream selector is 3..=4096 bytes");
        }
        if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
            return Err("a stream selector is one {label=\"value\", ...} set");
        }
        let inner = &trimmed[1..trimmed.len() - 1];
        if !unquoted_free_of(inner, &['{', '}', '|']) {
            return Err("a stream selector holds no pipeline: the probe adds the level filter");
        }
        if !inner.contains(['=', '~']) {
            return Err("a stream selector holds at least one matcher");
        }
        if trimmed.chars().any(char::is_control) {
            return Err("a stream selector holds no control characters");
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn with_label(&self, name: &LabelName, value: &str) -> String {
        let inner = self.0[1..self.0.len() - 1].trim_end().trim_end_matches(',');
        format!("{{{inner}, {}=\"{}\"}}", name.as_str(), escape_logql(value))
    }
}

fn unquoted_free_of(text: &str, forbidden: &[char]) -> bool {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for character in text.chars() {
        match quote {
            Some(open) => {
                if escaped {
                    escaped = false;
                } else if character == '\\' && open == '"' {
                    escaped = true;
                } else if character == open {
                    quote = None;
                }
            },
            None if character == '"' || character == '`' => quote = Some(character),
            None if forbidden.contains(&character) => return false,
            None => {},
        }
    }
    quote.is_none()
}

#[must_use]
pub fn escape_logql(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if other.is_control() => {},
            other => out.push(other),
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct LogLevel(String);

impl LogLevel {
    fn parse(value: &str) -> Result<Self, &'static str> {
        if value.is_empty() || value.len() > 16 {
            return Err("a log level is 1..=16 characters");
        }
        if !value.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return Err("a log level holds only lowercase letters");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct ExcludedLine(String);

impl ExcludedLine {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        if value.len() < EXCLUDED_LINE_MIN_LEN || value.len() > EXCLUDED_LINE_MAX_LEN {
            return Err("an excluded log text is 3..=256 bytes");
        }
        if value.trim() != value {
            return Err("an excluded log text has no leading or trailing space");
        }
        if value.chars().any(char::is_control) {
            return Err("an excluded log text holds no control characters");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct Repo {
    owner: String,
    name: String,
}

impl<'de> serde::Deserialize<'de> for Repo {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Parts {
            owner: String,
            name: String,
        }
        let Parts { owner, name } = Parts::deserialize(deserializer)?;
        Self::parse(&format!("{owner}/{name}")).map_err(serde::de::Error::custom)
    }
}

impl Repo {
    #[must_use]
    pub fn same_repository(&self, other: &Self) -> bool {
        self.owner.eq_ignore_ascii_case(&other.owner) && self.name.eq_ignore_ascii_case(&other.name)
    }

    #[must_use]
    pub fn key(&self) -> String {
        self.to_string().to_ascii_lowercase()
    }

    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let Some((owner, name)) = value.split_once('/') else {
            return Err("a repository is owner/name");
        };
        let owner_ok = !owner.is_empty()
            && owner.len() <= REPO_OWNER_MAX_LEN
            && !owner.starts_with('-')
            && !owner.ends_with('-')
            && owner.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
        if !owner_ok {
            return Err("a repository owner is 1..=39 letters, digits or '-', not first or last");
        }
        let name_ok = !name.is_empty()
            && name.len() <= REPO_NAME_MAX_LEN
            && name != "."
            && name != ".."
            && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
        if !name_ok {
            return Err("a repository name is 1..=100 letters, digits, '.', '_' or '-'");
        }
        Ok(Self { owner: owner.to_owned(), name: name.to_owned() })
    }

    #[must_use]
    pub fn owner(&self) -> &str {
        &self.owner
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl std::fmt::Display for Repo {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}/{}", self.owner, self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct GithubLabel(String);

impl GithubLabel {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let count = value.chars().count();
        if value.trim().is_empty() || count > GITHUB_LABEL_MAX_CHARS {
            return Err("a GitHub label is 1..=50 characters");
        }
        if value.trim() != value {
            return Err("a GitHub label has no leading or trailing space");
        }
        if value.chars().any(|character| {
            character.is_control() || character == ',' || crate::finding::is_invisible(character)
        }) {
            return Err("a GitHub label holds no control characters and no ','");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct SubjectPattern(String);

impl SubjectPattern {
    fn parse(value: &str) -> Result<Self, &'static str> {
        let count = value.chars().count();
        if count == 0 || count > crate::finding::SUBJECT_MAX_CHARS {
            return Err("a subject pattern is 1..=128 characters");
        }
        if value.chars().any(|character| character.is_whitespace() || character.is_control()) {
            return Err("a subject pattern holds no spaces or control characters");
        }
        if value.contains("**") {
            return Err("a subject pattern uses single '*' wildcards");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn literal(value: &str) -> Option<Self> {
        Self::parse(value).ok().filter(|_| !value.contains('*'))
    }

    #[must_use]
    pub fn matches(&self, subject: &str) -> bool {
        glob_matches(self.0.as_bytes(), subject.as_bytes())
    }
}

fn glob_matches(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0_usize, 0_usize);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((star_p, star_t)) = star {
            p = star_p;
            t = star_t + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|byte| *byte == b'*')
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct GrafanaUrl(String);

impl GrafanaUrl {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        parse_service_url(
            value,
            "a Grafana URL is at most 512 bytes",
            "a Grafana URL starts with https:// or http://",
            "a Grafana URL names a host",
            "a Grafana URL holds no query, fragment, credentials or spaces",
        )
        .map(Self)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn authority(&self) -> &str {
        url_authority(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct ConsoleUrl(String);

impl ConsoleUrl {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        parse_service_url(
            value,
            "a console URL is at most 512 bytes",
            "a console URL starts with https:// or http://",
            "a console URL names a host",
            "a console URL holds no query, fragment, credentials or spaces",
        )
        .map(Self)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn authority(&self) -> &str {
        url_authority(&self.0)
    }

    #[must_use]
    pub fn join(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("{}{path}", self.0)
        } else {
            format!("{}/{path}", self.0)
        }
    }

    #[must_use]
    pub fn finding(&self, fingerprint: impl std::fmt::Display) -> String {
        format!("{}/inbox/finding/{fingerprint}", self.0)
    }

    #[must_use]
    pub fn suggestion(&self, id: impl std::fmt::Display) -> String {
        format!("{}/inbox/suggestion/{id}", self.0)
    }

    #[must_use]
    pub fn suggestion_screen(
        &self,
        suggestion_id: impl std::fmt::Display,
        screen_id: impl std::fmt::Display,
    ) -> String {
        format!("{}/suggestions/{suggestion_id}/screens/{screen_id}", self.0)
    }

    #[must_use]
    pub fn run(&self, run_id: impl std::fmt::Display) -> String {
        format!("{}/runs/{run_id}", self.0)
    }

    #[must_use]
    pub fn insight(&self, project: impl std::fmt::Display, id: impl std::fmt::Display) -> String {
        format!("{}/projects/{project}/observability/insights/{id}", self.0)
    }

    #[must_use]
    pub fn machines(&self) -> String {
        format!("{}/machines", self.0)
    }

    #[must_use]
    pub fn learning(&self) -> String {
        format!("{}/inbox/checks#learning", self.0)
    }

    #[must_use]
    pub fn inbox_probe(&self) -> String {
        format!("{}/inbox", self.0)
    }
}

impl std::fmt::Display for ConsoleUrl {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::str::FromStr for ConsoleUrl {
    type Err = &'static str;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::parse(raw)
    }
}

fn parse_service_url(
    value: &str,
    too_long: &'static str,
    bad_scheme: &'static str,
    missing_host: &'static str,
    bad_chars: &'static str,
) -> Result<String, &'static str> {
    let trimmed = value.trim_end_matches('/');
    if trimmed.len() > URL_MAX_LEN {
        return Err(too_long);
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or(bad_scheme)?;
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || host.starts_with(':') || host.ends_with(':') {
        return Err(missing_host);
    }
    if trimmed.chars().any(|character| {
        character.is_whitespace()
            || character.is_control()
            || crate::finding::is_invisible(character)
            || "?#@\"'<>\\`()".contains(character)
    }) {
        return Err(bad_chars);
    }
    Ok(trimmed.to_owned())
}

fn url_authority(url: &str) -> &str {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or("");
    rest.split('/').next().unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct TitleTemplate(String);

impl TitleTemplate {
    fn parse(value: &str) -> Result<Self, &'static str> {
        let count = value.chars().count();
        if value.trim().is_empty() || count > crate::finding::TITLE_MAX_CHARS {
            return Err("a title is 1..=120 characters");
        }
        if value.chars().any(char::is_control) {
            return Err("a title holds no control characters");
        }
        let mut rest = value;
        while let Some(open) = rest.find('{') {
            if rest[..open].contains('}') {
                return Err("a title's '}' closes a placeholder");
            }
            let after = &rest[open..];
            let Some(close) = after.find('}') else {
                return Err("a title's '{' is closed by '}'");
            };
            let name = &after[1..close];
            if name != "value" && name != "subject" && LabelName::parse(name).is_err() {
                return Err("a title's placeholders are {value}, {subject} or {<label name>}");
            }
            rest = &after[close + 1..];
        }
        if rest.contains('}') {
            return Err("a title's '}' closes a placeholder");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn render(
        &self,
        value: f64,
        subject: &crate::finding::Subject,
        labels: &std::collections::BTreeMap<String, String>,
    ) -> String {
        let mut filled = String::with_capacity(self.0.len() + 32);
        let mut rest = self.0.as_str();
        while let Some(open) = rest.find('{') {
            filled.push_str(&rest[..open]);
            let after = &rest[open..];
            let Some(close) = after.find('}') else {
                break;
            };
            match &after[1..close] {
                "value" => {
                    let counts = after[close + 1..].starts_with(" time");
                    filled.push_str(&rounded(value, counts));
                },
                "subject" => filled.push_str(subject.as_str()),
                name => filled.push_str(labels.get(name).map_or("", String::as_str)),
            }
            rest = &after[close + 1..];
        }
        filled.push_str(rest);
        crate::finding::one_line(&filled, crate::finding::TITLE_MAX_CHARS)
    }
}

fn whole(value: f64) -> Option<u32> {
    format!("{value:.0}").parse().ok()
}

#[must_use]
pub fn can_mute_subject(subject: &crate::finding::Subject) -> bool {
    SubjectPattern::literal(subject.as_str()).is_some()
}

#[must_use]
pub fn format_value(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let shown = format!("{value:.3}");
    let trimmed = shown.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" { "0".to_owned() } else { trimmed.to_owned() }
}

#[must_use]
pub fn rounded(value: f64, counts: bool) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let size = value.abs();
    let shown = if size >= 100.0 || (counts && size >= 1.0) {
        return format!("{value:.0}");
    } else if size >= 1.0 {
        format!("{value:.1}")
    } else if size >= 0.1 {
        format!("{value:.2}")
    } else {
        format!("{value:.3}")
    };
    let trimmed = shown.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" { "0".to_owned() } else { trimmed.to_owned() }
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    sentinel: Option<RawPolicy>,
    #[serde(default)]
    route: Vec<RawRoute>,
    #[serde(default)]
    metric_probe: Vec<RawMetricProbe>,
    #[serde(default)]
    log_probe: Vec<RawLogProbe>,
    #[serde(default)]
    alert_probe: Vec<RawAlertProbe>,
    #[serde(default)]
    shared_service: Vec<RawSharedService>,
    #[serde(default)]
    test_probe: Vec<RawTestProbe>,
    #[serde(default)]
    mute: Vec<RawMute>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTestProbe {
    name: String,
    project: String,
    consecutive_failures: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPolicy {
    default_repo: String,
    default_evidence: Option<EvidencePolicy>,
    default_visibility: Option<RepoVisibility>,
    grafana_url: Option<String>,
    #[serde(alias = "garimpo_url")]
    console_url: Option<String>,
    min_severity: Option<String>,
    max_suggestions_per_hour: Option<u32>,
    max_suggestions_per_day: Option<u32>,
    max_suggestions_per_repo_per_hour: Option<u32>,
    max_suggestions_per_repo_per_day: Option<u32>,
    max_model_calls_per_day: Option<u32>,
    recurrence_after_hours: Option<u32>,
    withdraw_after_hours: Option<u32>,
    quiet_after_hours: Option<u32>,
    close_on_quiet: Option<bool>,
    cluster_datasource_uid: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRoute {
    subjects: Vec<String>,
    repo: String,
    #[serde(default)]
    labels: Vec<String>,
    evidence: Option<EvidencePolicy>,
    visibility: Option<RepoVisibility>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMetricProbe {
    name: String,
    datasource_uid: String,
    promql: Option<String>,
    logql: Option<String>,
    op: Comparison,
    threshold: f64,
    #[serde(default)]
    identity_labels: Vec<String>,
    subject_label: String,
    severity: Option<String>,
    title: String,
    runbook: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLogProbe {
    name: String,
    datasource_uid: String,
    selector: String,
    #[serde(default)]
    exclude: Vec<String>,
    levels: Option<Vec<String>>,
    subject_label: Option<String>,
    window_minutes: Option<u32>,
    baseline_offset_hours: Option<u32>,
    min_count: Option<u32>,
    spike_ratio: Option<f64>,
    sample_lines: Option<u32>,
    templates: Option<u32>,
    severity: Option<String>,
    runbook: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAlertProbe {
    name: String,
    #[serde(default)]
    matchers: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    exclude: std::collections::BTreeMap<String, Vec<String>>,
    min_active_minutes: Option<u32>,
    identity_labels: Option<Vec<String>>,
    subject_labels: Option<Vec<String>>,
    default_severity: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSharedService {
    name: String,
    namespace: String,
    workload: String,
    used_by: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMute {
    fingerprint: Option<String>,
    probe: Option<String>,
    subject: Option<String>,
    reason: String,
}

#[derive(Default)]
struct Errors {
    list: Vec<ValidationError>,
}

impl Errors {
    fn check<T>(
        &mut self,
        path: impl Fn() -> String,
        parsed: Result<T, &'static str>,
    ) -> Option<T> {
        match parsed {
            Ok(value) => Some(value),
            Err(reason) => {
                self.list.push(ValidationError::Invalid { path: path(), reason });
                None
            },
        }
    }

    fn bounded(&mut self, path: &str, value: Option<u32>, default: u32, min: u32, max: u32) -> u32 {
        let chosen = value.unwrap_or(default);
        if chosen < min || chosen > max {
            self.list.push(ValidationError::OutOfBounds {
                path: path.to_owned(),
                value: chosen.to_string(),
                min: min.to_string(),
                max: max.to_string(),
            });
            return default;
        }
        chosen
    }

    fn count(&mut self, path: &str, count: usize, max: usize) {
        if count > max {
            self.list.push(ValidationError::TooMany { path: path.to_owned(), count, max });
        }
    }

    fn severity(&mut self, path: &str, value: Option<&str>) -> crate::finding::Severity {
        let Some(text) = value else {
            return crate::finding::Severity::Warning;
        };
        match text {
            "info" => crate::finding::Severity::Info,
            "warning" => crate::finding::Severity::Warning,
            "critical" => crate::finding::Severity::Critical,
            _ => {
                self.list.push(ValidationError::Invalid {
                    path: path.to_owned(),
                    reason: "a severity is info, warning or critical",
                });
                crate::finding::Severity::Warning
            },
        }
    }

    fn text(&mut self, path: &str, value: Option<String>, max_chars: usize) -> Option<String> {
        let text = value?;
        if text.trim().is_empty() || text.chars().count() > max_chars {
            self.list.push(ValidationError::Invalid {
                path: path.to_owned(),
                reason: "a text is non-blank and within its length",
            });
            return None;
        }
        if text.chars().any(|character| character.is_control() && character != '\n') {
            self.list.push(ValidationError::Invalid {
                path: path.to_owned(),
                reason: "a text holds no control characters but newlines",
            });
            return None;
        }
        Some(text.trim().to_owned())
    }

    fn label_names(&mut self, path: &str, values: &[String], max: usize) -> Vec<LabelName> {
        self.count(path, values.len(), max);
        let mut out: Vec<LabelName> = Vec::with_capacity(values.len().min(max));
        for (index, value) in values.iter().take(max).enumerate() {
            let Some(name) = self.check(|| format!("{path}[{index}]"), LabelName::parse(value))
            else {
                continue;
            };
            if out.contains(&name) {
                self.list.push(ValidationError::Duplicate {
                    path: format!("{path}[{index}]"),
                    value: value.clone(),
                });
                continue;
            }
            out.push(name);
        }
        out
    }

    fn config(&mut self, raw: RawConfig) -> Option<Config> {
        let Some(raw_policy) = raw.sentinel else {
            self.list.push(ValidationError::Invalid {
                path: "sentinel".to_owned(),
                reason: "the [sentinel] table is required",
            });
            return None;
        };
        let policy = self.policy(&raw_policy);
        self.count("route", raw.route.len(), ROUTES_MAX);
        let routes: Vec<Route> = raw
            .route
            .into_iter()
            .take(ROUTES_MAX)
            .enumerate()
            .filter_map(|(index, route)| self.route(index, &route))
            .collect();
        let mut repo_evidence: std::collections::BTreeMap<String, EvidencePolicy> =
            std::collections::BTreeMap::new();
        if let Some(ref policy) = policy {
            repo_evidence.insert(policy.default_repo.key(), policy.default_evidence);
        }
        for (index, route) in routes.iter().enumerate() {
            if let Some(&previous) = repo_evidence.get(&route.repo.key()) {
                if previous != route.evidence {
                    self.list.push(ValidationError::Invalid {
                        path: format!("route[{index}].evidence"),
                        reason: "every route to one repo uses the same evidence policy",
                    });
                }
            } else {
                repo_evidence.insert(route.repo.key(), route.evidence);
            }
        }
        let probes = raw.metric_probe.len()
            + raw.log_probe.len()
            + raw.alert_probe.len()
            + raw.test_probe.len();
        self.count("probes", probes, PROBES_MAX);
        if probes == 0 {
            self.list.push(ValidationError::NoProbes);
        }
        let mut declared_names: Vec<ProbeName> = Vec::with_capacity(probes.min(PROBES_MAX));
        let metric_probes: Vec<MetricProbe> = raw
            .metric_probe
            .into_iter()
            .take(PROBES_MAX)
            .enumerate()
            .filter_map(|(index, probe)| self.metric_probe(index, probe, &mut declared_names))
            .collect();
        let log_probes: Vec<LogProbe> = raw
            .log_probe
            .into_iter()
            .take(PROBES_MAX)
            .enumerate()
            .filter_map(|(index, probe)| self.log_probe(index, probe, &mut declared_names))
            .collect();
        let alert_probes: Vec<AlertProbe> = raw
            .alert_probe
            .into_iter()
            .take(PROBES_MAX)
            .enumerate()
            .filter_map(|(index, probe)| self.alert_probe(index, probe, &mut declared_names))
            .collect();
        let mut test_probes = Vec::new();
        let mut projects = std::collections::BTreeSet::new();
        for (index, probe) in raw.test_probe.into_iter().take(PROBES_MAX).enumerate() {
            let path = format!("test_probe[{index}]");
            let Some(name) = self.check(|| format!("{path}.name"), ProbeName::parse(&probe.name))
            else {
                continue;
            };
            declared_names.push(name.clone());
            let project = probe.project;
            if project.len() > 64
                || project.split('-').any(|part| {
                    part.is_empty()
                        || !part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                })
            {
                self.list.push(ValidationError::Invalid {
                    path: format!("{path}.project"),
                    reason: "expected a project slug",
                });
            }
            if !projects.insert(project.clone()) {
                self.list.push(ValidationError::Duplicate {
                    path: format!("{path}.project"),
                    value: project.clone(),
                });
            }
            let consecutive_failures = self.bounded(
                &format!("{path}.consecutive_failures"),
                probe.consecutive_failures,
                3,
                1,
                100,
            );
            let consecutive_failures = u16::try_from(consecutive_failures)
                .ok()
                .and_then(std::num::NonZeroU16::new)
                .unwrap_or_else(|| unreachable!("failure threshold is between 1 and 100"));
            test_probes.push(TestProbe { name, project, consecutive_failures });
        }
        let mut seen_names: Vec<&ProbeName> = Vec::with_capacity(declared_names.len());
        for name in &declared_names {
            if name.is_built_in() {
                self.list.push(ValidationError::Invalid {
                    path: "probes.name".to_owned(),
                    reason: "a probe can't take the name of a built-in probe",
                });
            }
            if seen_names.contains(&name) {
                self.list.push(ValidationError::Duplicate {
                    path: "probes.name".to_owned(),
                    value: name.as_str().to_owned(),
                });
            }
            seen_names.push(name);
        }
        self.count("mute", raw.mute.len(), MUTES_MAX);
        let mutes: Vec<Mute> = raw
            .mute
            .into_iter()
            .take(MUTES_MAX)
            .enumerate()
            .filter_map(|(index, mute)| self.mute(index, mute, &declared_names))
            .collect();
        let shared_services = self.shared_services(raw.shared_service);
        let policy = policy?;
        Some(Config {
            policy,
            routes,
            metric_probes,
            log_probes,
            alert_probes,
            shared_services,
            test_probes,
            mutes,
        })
    }

    fn policy(&mut self, raw: &RawPolicy) -> Option<Policy> {
        let default_repo =
            self.check(|| "sentinel.default_repo".to_owned(), Repo::parse(&raw.default_repo));
        let grafana_url = match raw.grafana_url.as_deref() {
            Some(url) => self.check(|| "sentinel.grafana_url".to_owned(), GrafanaUrl::parse(url)),
            None => None,
        };
        let console_url = match raw.console_url.as_deref() {
            Some(url) => self.check(|| "sentinel.console_url".to_owned(), ConsoleUrl::parse(url)),
            None => None,
        };
        let min_severity = self.severity("sentinel.min_severity", raw.min_severity.as_deref());
        let limits = crate::budget::Limits {
            per_hour: self.bounded(
                "sentinel.max_suggestions_per_hour",
                raw.max_suggestions_per_hour,
                DEFAULT_SUGGESTIONS_PER_HOUR,
                0,
                SUGGESTIONS_PER_HOUR_MAX,
            ),
            per_day: self.bounded(
                "sentinel.max_suggestions_per_day",
                raw.max_suggestions_per_day,
                DEFAULT_SUGGESTIONS_PER_DAY,
                0,
                SUGGESTIONS_PER_DAY_MAX,
            ),
            per_repo_per_hour: self.bounded(
                "sentinel.max_suggestions_per_repo_per_hour",
                raw.max_suggestions_per_repo_per_hour,
                DEFAULT_SUGGESTIONS_PER_REPO_PER_HOUR,
                0,
                SUGGESTIONS_PER_HOUR_MAX,
            ),
            per_repo_per_day: self.bounded(
                "sentinel.max_suggestions_per_repo_per_day",
                raw.max_suggestions_per_repo_per_day,
                DEFAULT_SUGGESTIONS_PER_REPO_PER_DAY,
                0,
                SUGGESTIONS_PER_DAY_MAX,
            ),
        };
        let max_model_calls_per_day = self.bounded(
            "sentinel.max_model_calls_per_day",
            raw.max_model_calls_per_day,
            DEFAULT_MODEL_CALLS_PER_DAY,
            0,
            MODEL_CALLS_PER_DAY_MAX,
        );
        let recurrence_after_hours = self.bounded(
            "sentinel.recurrence_after_hours",
            raw.recurrence_after_hours,
            DEFAULT_RECURRENCE_HOURS,
            RECURRENCE_HOURS_MIN,
            RECURRENCE_HOURS_MAX,
        );
        let withdraw_after_hours = self.bounded(
            "sentinel.withdraw_after_hours",
            raw.withdraw_after_hours,
            DEFAULT_WITHDRAW_HOURS,
            WITHDRAW_HOURS_MIN,
            WITHDRAW_HOURS_MAX,
        );
        let quiet_after_hours = self.bounded(
            "sentinel.quiet_after_hours",
            raw.quiet_after_hours,
            DEFAULT_QUIET_HOURS,
            QUIET_HOURS_MIN,
            QUIET_HOURS_MAX,
        );
        let close_on_quiet = raw.close_on_quiet.unwrap_or(false);
        let cluster_datasource_uid = raw.cluster_datasource_uid.as_deref().and_then(|uid| {
            self.check(|| "sentinel.cluster_datasource_uid".to_owned(), DatasourceUid::parse(uid))
        });
        Some(Policy {
            default_repo: default_repo?,
            default_evidence: raw.default_evidence.unwrap_or(EvidencePolicy::Templates),
            default_visibility: raw.default_visibility.unwrap_or(RepoVisibility::Public),
            grafana_url,
            console_url,
            min_severity,
            limits,
            max_model_calls_per_day,
            recurrence_after_hours,
            withdraw_after_hours,
            quiet_after_hours,
            close_on_quiet,
            cluster_datasource_uid,
        })
    }

    fn route(&mut self, index: usize, raw: &RawRoute) -> Option<Route> {
        let path = format!("route[{index}]");
        if raw.subjects.is_empty() {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.subjects"),
                reason: "a route matches at least one subject",
            });
        }
        self.count(&format!("{path}.subjects"), raw.subjects.len(), SUBJECT_PATTERNS_MAX);
        let subjects: Vec<SubjectPattern> = raw
            .subjects
            .iter()
            .take(SUBJECT_PATTERNS_MAX)
            .enumerate()
            .filter_map(|(at, subject)| {
                self.check(|| format!("{path}.subjects[{at}]"), SubjectPattern::parse(subject))
            })
            .collect();
        let repo = self.check(|| format!("{path}.repo"), Repo::parse(&raw.repo));
        self.count(&format!("{path}.labels"), raw.labels.len(), LABELS_PER_ROUTE_MAX);
        let labels: Vec<GithubLabel> = raw
            .labels
            .iter()
            .take(LABELS_PER_ROUTE_MAX)
            .enumerate()
            .filter_map(|(at, label)| {
                self.check(|| format!("{path}.labels[{at}]"), GithubLabel::parse(label))
            })
            .collect();
        Some(Route {
            subjects,
            repo: repo?,
            labels,
            evidence: raw.evidence.unwrap_or(EvidencePolicy::Templates),
            visibility: raw.visibility.unwrap_or(RepoVisibility::Public),
        })
    }

    fn shared_services(&mut self, raw: Vec<RawSharedService>) -> Vec<SharedService> {
        self.count("shared_service", raw.len(), SHARED_SERVICES_MAX);
        let mut services: Vec<SharedService> = Vec::new();
        for (index, raw) in raw.into_iter().take(SHARED_SERVICES_MAX).enumerate() {
            let path = format!("shared_service[{index}]");
            let name = self.text(&format!("{path}.name"), Some(raw.name), SHARED_NAME_MAX_CHARS);
            let namespace =
                self.check(|| format!("{path}.namespace"), kubernetes_name(raw.namespace));
            let workload = self.check(|| format!("{path}.workload"), kubernetes_name(raw.workload));
            if raw.used_by.is_empty() {
                self.list.push(ValidationError::Invalid {
                    path: format!("{path}.used_by"),
                    reason: "a shared service names at least one app that uses it",
                });
            }
            self.count(&format!("{path}.used_by"), raw.used_by.len(), SUBJECT_PATTERNS_MAX);
            let used_by = raw
                .used_by
                .iter()
                .take(SUBJECT_PATTERNS_MAX)
                .enumerate()
                .filter_map(|(at, app)| {
                    self.check(|| format!("{path}.used_by[{at}]"), SubjectPattern::parse(app))
                })
                .collect();
            let (Some(name), Some(namespace), Some(workload)) = (name, namespace, workload) else {
                continue;
            };
            if services.iter().any(|other| other.name == name) {
                self.list
                    .push(ValidationError::Duplicate { path: format!("{path}.name"), value: name });
                continue;
            }
            services.push(SharedService { name, namespace, workload, used_by });
        }
        services
    }

    fn metric_query(
        &mut self,
        path: &str,
        promql: Option<&str>,
        logql: Option<&str>,
    ) -> Option<(QueryLanguage, Query)> {
        let (language, text) = match (promql, logql) {
            (Some(text), None) => (QueryLanguage::Promql, text),
            (None, Some(text)) => (QueryLanguage::Logql, text),
            (None, None) | (Some(_), Some(_)) => {
                self.list.push(ValidationError::Invalid {
                    path: format!("{path}.promql"),
                    reason: "a metric probe has either promql or logql",
                });
                return None;
            },
        };
        let query = self.check(|| format!("{path}.{}", language.as_str()), Query::parse(text))?;
        Some((language, query))
    }

    fn excluded_labels(
        &mut self,
        path: &str,
        raw: &std::collections::BTreeMap<String, Vec<String>>,
    ) -> Vec<(LabelName, Vec<String>)> {
        self.count(path, raw.len(), MATCHERS_MAX);
        let mut excluded = Vec::with_capacity(raw.len().min(MATCHERS_MAX));
        for (key, values) in raw.iter().take(MATCHERS_MAX) {
            let path = format!("{path}.{key}");
            self.count(&path, values.len(), EXCLUDED_VALUES_MAX);
            let label = self.check(|| path.clone(), LabelName::parse(key));
            let mut kept: Vec<String> = Vec::with_capacity(values.len().min(EXCLUDED_VALUES_MAX));
            for (index, value) in values.iter().take(EXCLUDED_VALUES_MAX).enumerate() {
                if value.trim().is_empty()
                    || value.len() > MATCHER_VALUE_MAX_LEN
                    || value.chars().any(char::is_control)
                {
                    self.list.push(ValidationError::Invalid {
                        path: format!("{path}[{index}]"),
                        reason: "an excluded value is 1..=256 bytes with no control characters",
                    });
                } else if kept.contains(value) {
                    self.list.push(ValidationError::Duplicate {
                        path: format!("{path}[{index}]"),
                        value: value.clone(),
                    });
                } else {
                    kept.push(value.clone());
                }
            }
            if values.is_empty() {
                self.list.push(ValidationError::Invalid {
                    path: path.clone(),
                    reason: "an excluded label lists at least one value",
                });
            }
            if let Some(label) = label {
                excluded.push((label, kept));
            }
        }
        excluded
    }

    fn excluded_lines(&mut self, path: &str, raw: &[String]) -> Vec<ExcludedLine> {
        self.count(path, raw.len(), EXCLUDED_LINES_MAX);
        let mut excluded: Vec<ExcludedLine> = Vec::with_capacity(raw.len().min(EXCLUDED_LINES_MAX));
        for (index, value) in raw.iter().take(EXCLUDED_LINES_MAX).enumerate() {
            let Some(line) = self.check(|| format!("{path}[{index}]"), ExcludedLine::parse(value))
            else {
                continue;
            };
            if excluded.contains(&line) {
                self.list.push(ValidationError::Duplicate {
                    path: format!("{path}[{index}]"),
                    value: value.clone(),
                });
                continue;
            }
            excluded.push(line);
        }
        excluded
    }

    fn metric_probe(
        &mut self,
        index: usize,
        raw: RawMetricProbe,
        declared_names: &mut Vec<ProbeName>,
    ) -> Option<MetricProbe> {
        let path = format!("metric_probe[{index}]");
        let name = self.check(|| format!("{path}.name"), ProbeName::parse(&raw.name));
        if let Some(ref parsed) = name {
            declared_names.push(parsed.clone());
        }
        let datasource_uid = self
            .check(|| format!("{path}.datasource_uid"), DatasourceUid::parse(&raw.datasource_uid));
        let query = self.metric_query(&path, raw.promql.as_deref(), raw.logql.as_deref());
        if !raw.threshold.is_finite() {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.threshold"),
                reason: "a threshold is a finite number",
            });
        }
        let identity_labels = self.label_names(
            &format!("{path}.identity_labels"),
            &raw.identity_labels,
            IDENTITY_LABELS_MAX,
        );
        let subject_label =
            self.check(|| format!("{path}.subject_label"), LabelName::parse(&raw.subject_label));
        let severity = self.severity(&format!("{path}.severity"), raw.severity.as_deref());
        let title = self.check(|| format!("{path}.title"), TitleTemplate::parse(&raw.title));
        let runbook = self.text(&format!("{path}.runbook"), raw.runbook, RUNBOOK_MAX_CHARS);
        let (language, query) = query?;
        Some(MetricProbe {
            name: name?,
            datasource_uid: datasource_uid?,
            language,
            query,
            comparison: raw.op,
            threshold: if raw.threshold.is_finite() { raw.threshold } else { return None },
            identity_labels,
            subject_label: subject_label?,
            severity,
            title: title?,
            runbook,
        })
    }

    fn log_probe(
        &mut self,
        index: usize,
        raw: RawLogProbe,
        declared_names: &mut Vec<ProbeName>,
    ) -> Option<LogProbe> {
        let path = format!("log_probe[{index}]");
        let name = self.check(|| format!("{path}.name"), ProbeName::parse(&raw.name));
        if let Some(ref parsed) = name {
            declared_names.push(parsed.clone());
        }
        let datasource_uid = self
            .check(|| format!("{path}.datasource_uid"), DatasourceUid::parse(&raw.datasource_uid));
        let selector =
            self.check(|| format!("{path}.selector"), StreamSelector::parse(&raw.selector));
        let exclude = self.excluded_lines(&format!("{path}.exclude"), &raw.exclude);
        let raw_levels = raw
            .levels
            .unwrap_or_else(|| DEFAULT_LEVELS.iter().map(|level| (*level).to_owned()).collect());
        if raw_levels.is_empty() {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.levels"),
                reason: "a log probe watches at least one level",
            });
        }
        self.count(&format!("{path}.levels"), raw_levels.len(), LEVELS_MAX);
        let levels: Vec<LogLevel> = raw_levels
            .iter()
            .take(LEVELS_MAX)
            .enumerate()
            .filter_map(|(at, level)| {
                self.check(|| format!("{path}.levels[{at}]"), LogLevel::parse(level))
            })
            .collect();
        let subject_label = self.check(
            || format!("{path}.subject_label"),
            LabelName::parse(raw.subject_label.as_deref().unwrap_or(DEFAULT_SUBJECT_LABEL)),
        );
        let window_minutes = self.bounded(
            &format!("{path}.window_minutes"),
            raw.window_minutes,
            DEFAULT_WINDOW_MINUTES,
            WINDOW_MINUTES_MIN,
            WINDOW_MINUTES_MAX,
        );
        let baseline_offset_hours = self.bounded(
            &format!("{path}.baseline_offset_hours"),
            raw.baseline_offset_hours,
            DEFAULT_BASELINE_OFFSET_HOURS,
            BASELINE_OFFSET_HOURS_MIN,
            BASELINE_OFFSET_HOURS_MAX,
        );
        if u64::from(baseline_offset_hours) * 60 < u64::from(window_minutes) {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.baseline_offset_hours"),
                reason: "the baseline window ends before the current window starts",
            });
        }
        let min_count = self.bounded(
            &format!("{path}.min_count"),
            raw.min_count,
            DEFAULT_MIN_COUNT,
            1,
            MIN_COUNT_MAX,
        );
        let spike_ratio = raw.spike_ratio.unwrap_or(DEFAULT_SPIKE_RATIO);
        if !(SPIKE_RATIO_MIN..=SPIKE_RATIO_MAX).contains(&spike_ratio) {
            self.list.push(ValidationError::OutOfBounds {
                path: format!("{path}.spike_ratio"),
                value: spike_ratio.to_string(),
                min: SPIKE_RATIO_MIN.to_string(),
                max: SPIKE_RATIO_MAX.to_string(),
            });
        }
        let sample_lines = self.bounded(
            &format!("{path}.sample_lines"),
            raw.sample_lines,
            DEFAULT_SAMPLE_LINES,
            1,
            SAMPLE_LINES_MAX,
        );
        let templates = self.bounded(
            &format!("{path}.templates"),
            raw.templates,
            DEFAULT_LOG_TEMPLATES,
            1,
            LOG_TEMPLATES_MAX,
        );
        let severity = self.severity(&format!("{path}.severity"), raw.severity.as_deref());
        let runbook = self.text(&format!("{path}.runbook"), raw.runbook, RUNBOOK_MAX_CHARS);
        Some(LogProbe {
            name: name?,
            datasource_uid: datasource_uid?,
            selector: selector?,
            exclude,
            levels,
            subject_label: subject_label?,
            window_minutes,
            baseline_offset_hours,
            min_count,
            spike_ratio: if spike_ratio.is_finite() { spike_ratio } else { DEFAULT_SPIKE_RATIO },
            sample_lines,
            templates,
            severity,
            runbook,
        })
    }

    fn alert_probe(
        &mut self,
        index: usize,
        raw: RawAlertProbe,
        declared_names: &mut Vec<ProbeName>,
    ) -> Option<AlertProbe> {
        let path = format!("alert_probe[{index}]");
        let name = self.check(|| format!("{path}.name"), ProbeName::parse(&raw.name));
        if let Some(ref parsed) = name {
            declared_names.push(parsed.clone());
        }
        self.count(&format!("{path}.matchers"), raw.matchers.len(), MATCHERS_MAX);
        let mut matchers = Vec::with_capacity(raw.matchers.len().min(MATCHERS_MAX));
        for (key, value) in raw.matchers.iter().take(MATCHERS_MAX) {
            let label = self.check(|| format!("{path}.matchers.{key}"), LabelName::parse(key));
            if value.len() > MATCHER_VALUE_MAX_LEN || value.chars().any(char::is_control) {
                self.list.push(ValidationError::Invalid {
                    path: format!("{path}.matchers.{key}"),
                    reason: "a matcher value is at most 256 bytes with no control characters",
                });
                continue;
            }
            if let Some(label) = label {
                matchers.push((label, value.clone()));
            }
        }
        let exclude = self.excluded_labels(&format!("{path}.exclude"), &raw.exclude);
        let min_active_minutes = self.bounded(
            &format!("{path}.min_active_minutes"),
            raw.min_active_minutes,
            0,
            0,
            ACTIVE_MINUTES_MAX,
        );
        let identity = raw.identity_labels.unwrap_or_else(|| {
            DEFAULT_ALERT_IDENTITY_LABELS.iter().map(|label| (*label).to_owned()).collect()
        });
        let identity_labels =
            self.label_names(&format!("{path}.identity_labels"), &identity, IDENTITY_LABELS_MAX);
        let subjects = raw.subject_labels.unwrap_or_else(|| {
            DEFAULT_ALERT_SUBJECT_LABELS.iter().map(|label| (*label).to_owned()).collect()
        });
        if subjects.is_empty() {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.subject_labels"),
                reason: "an alert probe names at least one subject label",
            });
        }
        let subject_labels =
            self.label_names(&format!("{path}.subject_labels"), &subjects, IDENTITY_LABELS_MAX);
        let default_severity =
            self.severity(&format!("{path}.default_severity"), raw.default_severity.as_deref());
        Some(AlertProbe {
            name: name?,
            matchers,
            exclude,
            min_active_minutes,
            identity_labels,
            subject_labels,
            default_severity,
        })
    }

    fn mute(&mut self, index: usize, raw: RawMute, probes: &[ProbeName]) -> Option<Mute> {
        let path = format!("mute[{index}]");
        let has_target = raw.fingerprint.is_some() || raw.probe.is_some();
        if !has_target {
            self.list.push(ValidationError::Invalid {
                path: path.clone(),
                reason: "a mute names a fingerprint or a probe",
            });
        }
        let mut ok = has_target;
        let fingerprint = match raw.fingerprint.as_deref() {
            Some(hex) => {
                let parsed = self.check(
                    || format!("{path}.fingerprint"),
                    crate::fingerprint::Fingerprint::parse(hex)
                        .map_err(|_| "a fingerprint is 16 lowercase hex characters"),
                );
                if parsed.is_none() {
                    ok = false;
                }
                parsed
            },
            None => None,
        };
        let probe = match raw.probe.as_deref() {
            Some(name) => match self.check(|| format!("{path}.probe"), ProbeName::parse(name)) {
                Some(parsed) if parsed.is_built_in() || probes.contains(&parsed) => Some(parsed),
                Some(_) => {
                    self.list.push(ValidationError::Invalid {
                        path: format!("{path}.probe"),
                        reason: "a mute names a probe this file declares",
                    });
                    ok = false;
                    None
                },
                None => {
                    ok = false;
                    None
                },
            },
            None => None,
        };
        let subject = match raw.subject.as_deref() {
            Some(pattern) => {
                let parsed =
                    self.check(|| format!("{path}.subject"), SubjectPattern::parse(pattern));
                if parsed.is_none() {
                    ok = false;
                }
                parsed
            },
            None => None,
        };
        let reason = self.text(&format!("{path}.reason"), Some(raw.reason), REASON_MAX_CHARS);
        if !ok {
            return None;
        }
        let reason = reason?;
        let target = match (fingerprint, probe) {
            (Some(fingerprint), probe) => MuteTarget::Fingerprint { fingerprint, probe, subject },
            (None, Some(probe)) => MuteTarget::Probe { probe, subject },
            (None, None) => unreachable!("has_target proved fingerprint or probe is Some"),
        };
        Some(Mute { target, reason, accepted: false })
    }
}
