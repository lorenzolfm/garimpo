pub const REPORT_BYTES_MAX: usize = 8 * 1024 * 1024;
pub const FAILED_MAX: usize = 40;
pub const NODES_PER_FAILED_MAX: usize = 5;
pub const SCREENSHOT_BASE64_BYTES_MAX: usize = 512 * 1024;

const TITLE_CHARS_MAX: usize = 200;
const TEXT_CHARS_MAX: usize = 300;
const PASSING_SCORE: f64 = 0.9;
const SCREENSHOT_PREFIX: &str = "data:image/jpeg;base64,";

const METRICS: [&str; 5] = [
    "first-contentful-paint",
    "largest-contentful-paint",
    "total-blocking-time",
    "cumulative-layout-shift",
    "speed-index",
];

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Report {
    pub url: String,
    pub lighthouse_version: String,
    pub scores: Vec<Score>,
    pub metrics: Vec<Metric>,
    pub failed: Vec<Failed>,
    pub failed_total: usize,
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub screenshot: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Score {
    pub category: String,
    pub score: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Metric {
    pub id: String,
    pub value: f64,
    pub unit: Option<String>,
    pub score: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Failed {
    pub id: String,
    pub category: String,
    pub title: String,
    pub score: f64,
    pub display_value: Option<String>,
    pub nodes: Vec<Node>,
    pub nodes_total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Node {
    pub selector: String,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditError {
    Unreadable,
    PageFailed(String),
}

impl std::fmt::Display for AuditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable => formatter.write_str("the audit answered with no Lighthouse report"),
            Self::PageFailed(reason) => write!(formatter, "Lighthouse can't audit it: {reason}"),
        }
    }
}

impl std::error::Error for AuditError {}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawResponse {
    lighthouse_result: RawReport,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReport {
    lighthouse_version: String,
    #[serde(default)]
    final_displayed_url: Option<String>,
    #[serde(default)]
    requested_url: Option<String>,
    #[serde(default)]
    runtime_error: Option<RawError>,
    #[serde(default)]
    run_warnings: Vec<String>,
    #[serde(default)]
    categories: std::collections::BTreeMap<String, RawCategory>,
    #[serde(default)]
    audits: std::collections::BTreeMap<String, RawAudit>,
}

#[derive(serde::Deserialize)]
struct RawError {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCategory {
    score: Option<f64>,
    #[serde(default)]
    audit_refs: Vec<RawReference>,
}

#[derive(serde::Deserialize)]
struct RawReference {
    id: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAudit {
    #[serde(default)]
    title: String,
    score: Option<f64>,
    score_display_mode: String,
    #[serde(default)]
    numeric_value: Option<f64>,
    #[serde(default)]
    numeric_unit: Option<String>,
    #[serde(default)]
    display_value: Option<String>,
    #[serde(default)]
    details: Option<serde_json::Value>,
}

fn text(raw: &str, chars_max: usize) -> String {
    crate::answer::clipped(&sentinel::redact::redact(raw).text, chars_max)
}

fn node_of(item: &serde_json::Value) -> Option<Node> {
    let node = item.get("node")?;
    let field = |name: &str| {
        text(node.get(name).and_then(serde_json::Value::as_str).unwrap_or(""), TEXT_CHARS_MAX)
    };
    Some(Node { selector: field("selector"), snippet: field("snippet") })
}

fn failed_audit(category: &str, id: &str, audit: &RawAudit) -> Option<Failed> {
    let score = audit.score.filter(|score| *score < PASSING_SCORE)?;
    if !matches!(audit.score_display_mode.as_str(), "binary" | "numeric" | "metricSavings") {
        return None;
    }
    let items = audit
        .details
        .as_ref()
        .and_then(|details| details.get("items"))
        .and_then(serde_json::Value::as_array);
    let found = || items.into_iter().flatten().filter_map(node_of);
    Some(Failed {
        id: id.to_owned(),
        category: category.to_owned(),
        title: text(&audit.title, TITLE_CHARS_MAX),
        score,
        display_value: audit.display_value.as_deref().map(|value| text(value, TITLE_CHARS_MAX)),
        nodes: found().take(NODES_PER_FAILED_MAX).collect(),
        nodes_total: found().count(),
    })
}

fn screenshot(audits: &std::collections::BTreeMap<String, RawAudit>) -> Option<String> {
    let data = audits.get("final-screenshot")?.details.as_ref()?.get("data")?.as_str()?;
    let encoded = data.strip_prefix(SCREENSHOT_PREFIX)?;
    let valid = !encoded.is_empty()
        && encoded.len() <= SCREENSHOT_BASE64_BYTES_MAX
        && encoded
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='));
    valid.then(|| encoded.to_owned())
}

pub fn parse(body: &[u8]) -> Result<Report, AuditError> {
    if body.len() > REPORT_BYTES_MAX {
        return Err(AuditError::Unreadable);
    }
    let RawResponse { lighthouse_result: raw } =
        serde_json::from_slice(body).map_err(|_| AuditError::Unreadable)?;
    if let Some(error) = raw.runtime_error.filter(|error| error.code != "NO_ERROR") {
        let reason = format!("{} {}", error.code, error.message);
        return Err(AuditError::PageFailed(text(reason.trim(), TEXT_CHARS_MAX)));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut failed = Vec::new();
    for (category, found) in &raw.categories {
        for reference in &found.audit_refs {
            let audit = raw.audits.get(&reference.id);
            let failure = audit.and_then(|audit| failed_audit(category, &reference.id, audit));
            if let Some(failure) = failure
                && seen.insert(reference.id.clone())
            {
                failed.push(failure);
            }
        }
    }
    failed.sort_by(|left, right| left.score.total_cmp(&right.score));
    let failed_total = failed.len();
    failed.truncate(FAILED_MAX);
    let metric = |id: &str| {
        let audit = raw.audits.get(id)?;
        Some(Metric {
            id: id.to_owned(),
            value: audit.numeric_value?,
            unit: audit.numeric_unit.clone(),
            score: audit.score,
        })
    };
    Ok(Report {
        url: text(
            raw.final_displayed_url.or(raw.requested_url).as_deref().unwrap_or(""),
            TEXT_CHARS_MAX,
        ),
        lighthouse_version: text(&raw.lighthouse_version, TITLE_CHARS_MAX),
        scores: raw
            .categories
            .iter()
            .map(|(category, found)| Score { category: category.clone(), score: found.score })
            .collect(),
        metrics: METRICS.iter().filter_map(|id| metric(id)).collect(),
        failed,
        failed_total,
        warnings: raw
            .run_warnings
            .iter()
            .take(NODES_PER_FAILED_MAX)
            .map(|warning| text(warning, TEXT_CHARS_MAX))
            .collect(),
        screenshot: screenshot(&raw.audits),
    })
}
