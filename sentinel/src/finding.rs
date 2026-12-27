pub const SUBJECT_MAX_CHARS: usize = 128;
pub const TITLE_MAX_CHARS: usize = 120;
pub const EVIDENCE_LABELS_MAX: usize = 32;
pub const EVIDENCE_TEXT_MAX_CHARS: usize = 2_048;
pub const UNKNOWN_SUBJECT: &str = "unknown";
pub(crate) const UNNAMED_ALERT: &str = "unnamed alert";

const _: () = assert!(TITLE_MAX_CHARS < 256);
const _: () = assert!(SUBJECT_MAX_CHARS > UNKNOWN_SUBJECT.len());

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

impl Severity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }

    #[must_use]
    pub fn from_label(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "info" | "informational" | "notice" => Some(Self::Info),
            "warning" | "warn" | "minor" | "major" => Some(Self::Warning),
            "critical" | "crit" | "error" | "page" | "high" => Some(Self::Critical),
            _ => None,
        }
    }
}

impl std::fmt::Display for Severity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum ProbeKind {
    Metric,
    Logs,
    Alert,
    Failures,
    Mutants,
    Crash,
    Traces,
    Flaky,
    Digest,
}

impl ProbeKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Metric => "metric",
            Self::Logs => "logs",
            Self::Alert => "alert",
            Self::Failures => "failures",
            Self::Mutants => "mutants",
            Self::Crash => "crash",
            Self::Traces => "traces",
            Self::Flaky => "flaky",
            Self::Digest => "digest",
        }
    }
}

impl std::fmt::Display for ProbeKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct Subject(String);

impl<'de> serde::Deserialize<'de> for Subject {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(deserializer)?;
        Ok(Self::from_label(Some(&text)))
    }
}

impl Subject {
    #[must_use]
    pub fn from_label(value: Option<&str>) -> Self {
        let cleaned = value.map(|raw| crate::finding::one_line(raw, SUBJECT_MAX_CHARS));
        match cleaned {
            Some(text) if !text.is_empty() => Self(text),
            _ => Self(UNKNOWN_SUBJECT.to_owned()),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Subject {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Finding {
    pub(crate) fingerprint: crate::fingerprint::Fingerprint,
    pub(crate) probe: crate::config::ProbeName,
    pub(crate) kind: ProbeKind,
    pub(crate) subject: Subject,
    pub(crate) severity: Severity,
    pub(crate) title: String,
    pub(crate) runbook: Option<String>,
    pub(crate) evidence: Evidence,
}

impl Finding {
    #[must_use]
    pub fn from_parts(
        fingerprint: crate::fingerprint::Fingerprint,
        probe: crate::config::ProbeName,
        kind: ProbeKind,
        subject: Subject,
        severity: Severity,
        title: &str,
        runbook: Option<String>,
        evidence: Evidence,
    ) -> Self {
        let title = one_line(title, TITLE_MAX_CHARS);
        Self { fingerprint, probe, kind, subject, severity, title, runbook, evidence }.named()
    }

    pub(crate) fn named(mut self) -> Self {
        self.title = crate::problem::title(&self);
        self
    }

    #[must_use]
    pub const fn fingerprint(&self) -> crate::fingerprint::Fingerprint {
        self.fingerprint
    }

    #[must_use]
    pub const fn probe(&self) -> &crate::config::ProbeName {
        &self.probe
    }

    #[must_use]
    pub const fn kind(&self) -> ProbeKind {
        self.kind
    }

    #[must_use]
    pub const fn subject(&self) -> &Subject {
        &self.subject
    }

    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.severity
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[must_use]
    pub fn runbook(&self) -> Option<&str> {
        self.runbook.as_deref()
    }

    #[must_use]
    pub const fn alert(&self) -> Option<&AlertEvidence> {
        if let Evidence::Alert(alert) = &self.evidence { Some(alert) } else { None }
    }

    pub fn mark_shared_alert(&mut self) {
        if let Evidence::Alert(alert) = &mut self.evidence {
            alert.mark_shared();
        }
    }

    #[must_use]
    pub const fn can_be_explained(&self) -> bool {
        !matches!(self.evidence, Evidence::Digest(_))
    }

    #[must_use]
    pub const fn project_repo(&self) -> Option<&crate::config::Repo> {
        match &self.evidence {
            Evidence::Test { repo, .. } => Some(repo),
            Evidence::Metric(metric) => metric.project_repo.as_ref(),
            Evidence::Logs(logs) => logs.project_repo.as_ref(),
            Evidence::Traces(traces) => traces.project_repo.as_ref(),
            Evidence::Alert(_) | Evidence::Digest(_) => None,
        }
    }

    #[must_use]
    pub fn project_slug(&self) -> Option<&str> {
        match &self.evidence {
            Evidence::Metric(metric) => metric.project_slug.as_deref(),
            Evidence::Logs(logs) => logs.project_slug.as_deref(),
            Evidence::Traces(traces) => traces.project_slug.as_deref(),
            Evidence::Alert(_) | Evidence::Test { .. } | Evidence::Digest(_) => None,
        }
    }

    #[must_use]
    pub fn accepts_repo(&self, candidate: &crate::config::Repo) -> bool {
        match self.project_repo() {
            Some(repo) => repo.same_repository(candidate),
            None => true,
        }
    }

    #[must_use]
    pub const fn evidence(&self) -> &Evidence {
        &self.evidence
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Evidence {
    Metric(MetricEvidence),
    Logs(LogEvidence),
    Traces(TraceEvidence),
    Alert(AlertEvidence),
    Test { repo: crate::config::Repo, signal: TestSignal },
    Digest(Box<crate::learn::Digest>),
}

impl Evidence {
    #[must_use]
    pub const fn is_from_project_probe(&self) -> bool {
        match self {
            Self::Metric(metric) => metric.project_slug.is_some(),
            Self::Logs(logs) => logs.project_slug.is_some(),
            Self::Traces(traces) => traces.project_slug.is_some(),
            Self::Alert(_) | Self::Test { .. } | Self::Digest(_) => false,
        }
    }

    #[must_use]
    pub fn observed(&self, last_seen: time::OffsetDateTime) -> Option<f64> {
        match self {
            Self::Metric(metric) => Some(metric.value),
            Self::Logs(logs) => Some(logs.current),
            Self::Traces(traces) => Some(traces.value),
            Self::Alert(alert) => {
                let until = alert.ends_at.unwrap_or(last_seen);
                let minutes = (until - alert.starts_at).whole_minutes().max(0);
                Some(u32::try_from(minutes).map_or(f64::INFINITY, f64::from))
            },
            Self::Test { .. } | Self::Digest(_) => None,
        }
        .filter(|value| value.is_finite())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TestSignal {
    Crash {
        target: String,
        crash_kind: String,
        commit: String,
        signature: String,
        reproducer: String,
        regression_test: String,
    },
    Mutants {
        file: String,
        function: String,
        survivors: Vec<String>,
        #[serde(default)]
        omitted: u32,
    },
    Failures {
        target: String,
        runs: Vec<String>,
    },
    Flaky {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        test: Option<String>,
        check: String,
        proof: crate::flaky::Proof,
        failures: u32,
        attempts: u32,
        commits: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        streak: Option<crate::flaky::Streak>,
        runs: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MetricEvidence {
    pub(crate) datasource_uid: String,
    #[serde(default, skip_serializing_if = "crate::config::QueryLanguage::is_promql")]
    pub(crate) language: crate::config::QueryLanguage,
    pub(crate) query: String,
    pub(crate) value: f64,
    pub(crate) comparison: crate::config::Comparison,
    pub(crate) threshold: f64,
    pub(crate) labels: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) restarts: Option<crate::restarts::Restarts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) project_slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) project_repo: Option<crate::config::Repo>,
}

impl MetricEvidence {
    #[must_use]
    pub fn datasource_uid(&self) -> &str {
        &self.datasource_uid
    }

    #[must_use]
    pub const fn language(&self) -> crate::config::QueryLanguage {
        self.language
    }

    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    #[must_use]
    pub const fn value(&self) -> f64 {
        self.value
    }

    #[must_use]
    pub const fn comparison(&self) -> crate::config::Comparison {
        self.comparison
    }

    #[must_use]
    pub const fn threshold(&self) -> f64 {
        self.threshold
    }

    #[must_use]
    pub fn labels(&self) -> &[(String, String)] {
        &self.labels
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogVerdict {
    New,
    Spike,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LogEvidence {
    pub(crate) datasource_uid: String,
    pub(crate) volume_query: String,
    pub(crate) lines_query: String,
    pub(crate) window_minutes: u32,
    pub(crate) baseline_offset_hours: u32,
    pub(crate) current: f64,
    pub(crate) baseline: f64,
    pub(crate) verdict: LogVerdict,
    pub(crate) sampled: usize,
    pub(crate) templates: Vec<crate::template::TemplateCount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) project_slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) project_repo: Option<crate::config::Repo>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TraceEvidence {
    pub(crate) datasource_uid: String,
    pub(crate) query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) service: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) span_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) trace_id: Option<String>,
    pub(crate) value: f64,
    pub(crate) comparison: crate::config::Comparison,
    pub(crate) threshold: f64,
    pub(crate) window_seconds: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) p95_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sample_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) labels: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) project_slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) project_repo: Option<crate::config::Repo>,
}

impl TraceEvidence {
    #[must_use]
    pub fn datasource_uid(&self) -> &str {
        &self.datasource_uid
    }

    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    #[must_use]
    pub fn service(&self) -> Option<&str> {
        self.service.as_deref()
    }

    #[must_use]
    pub fn span_name(&self) -> Option<&str> {
        self.span_name.as_deref()
    }

    #[must_use]
    pub fn trace_id(&self) -> Option<&str> {
        self.trace_id.as_deref()
    }

    #[must_use]
    pub const fn value(&self) -> f64 {
        self.value
    }

    #[must_use]
    pub const fn comparison(&self) -> crate::config::Comparison {
        self.comparison
    }

    #[must_use]
    pub const fn threshold(&self) -> f64 {
        self.threshold
    }

    #[must_use]
    pub const fn window_seconds(&self) -> u32 {
        self.window_seconds
    }

    #[must_use]
    pub const fn p95_ms(&self) -> Option<f64> {
        self.p95_ms
    }

    #[must_use]
    pub const fn sample_count(&self) -> Option<u32> {
        self.sample_count
    }

    #[must_use]
    pub fn labels(&self) -> &[(String, String)] {
        &self.labels
    }
}

impl LogEvidence {
    #[must_use]
    pub fn datasource_uid(&self) -> &str {
        &self.datasource_uid
    }

    #[must_use]
    pub fn volume_query(&self) -> &str {
        &self.volume_query
    }

    #[must_use]
    pub fn lines_query(&self) -> &str {
        &self.lines_query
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
    pub const fn current(&self) -> f64 {
        self.current
    }

    #[must_use]
    pub const fn baseline(&self) -> f64 {
        self.baseline
    }

    #[must_use]
    pub const fn verdict(&self) -> LogVerdict {
        self.verdict
    }

    #[must_use]
    pub const fn sampled(&self) -> usize {
        self.sampled
    }

    #[must_use]
    pub fn templates(&self) -> &[crate::template::TemplateCount] {
        &self.templates
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertInstances {
    #[default]
    Unknown,
    Single(crate::fingerprint::Fingerprint),
    Shared,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AlertEvidence {
    #[serde(default)]
    pub(crate) instances: AlertInstances,
    pub(crate) alertname: String,
    pub(crate) labels: Vec<(String, String)>,
    pub(crate) summary: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) generator_url: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) starts_at: time::OffsetDateTime,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub(crate) ends_at: Option<time::OffsetDateTime>,
}

impl AlertEvidence {
    #[must_use]
    pub const fn instances(&self) -> AlertInstances {
        self.instances
    }

    pub fn mark_shared(&mut self) {
        self.instances = AlertInstances::Shared;
    }

    #[must_use]
    pub fn same_instance(&self, other: &Self) -> bool {
        matches!(self.instances, AlertInstances::Single(_)) && self.instances == other.instances
    }

    #[must_use]
    pub fn supersedes(&self, incoming: &Self) -> bool {
        self.same_instance(incoming)
            && (self.starts_at > incoming.starts_at
                || (self.starts_at == incoming.starts_at
                    && self.ends_at.is_some()
                    && self.ends_at >= incoming.ends_at))
    }

    #[must_use]
    pub fn alertname(&self) -> &str {
        &self.alertname
    }

    #[must_use]
    pub fn labels(&self) -> &[(String, String)] {
        &self.labels
    }

    #[must_use]
    pub fn summary(&self) -> Option<&str> {
        self.summary.as_deref()
    }

    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    #[must_use]
    pub fn generator_url(&self) -> Option<&str> {
        self.generator_url.as_deref()
    }

    #[must_use]
    pub const fn starts_at(&self) -> time::OffsetDateTime {
        self.starts_at
    }

    #[must_use]
    pub const fn ends_at(&self) -> Option<time::OffsetDateTime> {
        self.ends_at
    }
}

#[must_use]
pub fn one_line(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    let mut count = 0_usize;
    let mut pending_space = false;
    for character in text.chars() {
        if character.is_whitespace() || character.is_control() {
            pending_space = !out.is_empty();
            continue;
        }
        if is_invisible(character) {
            continue;
        }
        let needed = if pending_space { 2 } else { 1 };
        if count + needed > max_chars {
            break;
        }
        if pending_space {
            out.push(' ');
            count += 1;
            pending_space = false;
        }
        out.push(character);
        count += 1;
    }
    assert!(out.chars().count() <= max_chars);
    out
}

#[must_use]
pub fn bounded_text(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    for (count, character) in text.chars().enumerate() {
        if count >= max_chars {
            break;
        }
        if character == '\n' {
            out.push('\n');
        } else if character.is_control() || is_invisible(character) {
            out.push(' ');
        } else {
            out.push(character);
        }
    }
    out
}

pub(crate) const fn is_invisible(character: char) -> bool {
    matches!(
        character,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
    )
}
