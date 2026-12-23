pub const RESULT_BYTES_MAX: usize = 65_536;

#[expect(clippy::as_conversions, reason = "a u16 to a usize, which widens, as `From` isn't const")]
const fn widened(count: u16) -> usize {
    count as usize
}

const PROBES_MAX: usize = widened(database::queries::analyses::PROPOSALS_PER_ANALYSIS_MAX);
const INSIGHTS_MAX: usize = widened(database::queries::analyses::INSIGHTS_PER_ANALYSIS_MAX);
const EVIDENCE_MAX: usize = widened(database::queries::analyses::EVIDENCE_PER_INSIGHT_MAX);
const SUGGESTIONS_MAX: usize = widened(database::queries::analyses::SUGGESTIONS_PER_ANALYSIS_MAX);
const OPTIONS_MAX: usize = widened(database::queries::suggestions::OPTIONS_MAX);
const CITED_MAX: usize = widened(database::queries::suggestions::EVIDENCE_PER_SUGGESTION_MAX);

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observed {
    pub summary: String,
    pub probes: Vec<Probe>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub name: String,
    pub kind: String,
    pub feed_public_id: Option<String>,
    pub query: String,
    pub threshold: Option<Threshold>,
    pub window_seconds: i32,
    pub severity: String,
    pub rationale: String,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Threshold {
    pub comparator: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Investigated {
    pub summary: String,
    pub insights: Vec<Insight>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Insight {
    pub severity: String,
    pub title: String,
    pub summary: String,
    pub action: String,
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub result_id: String,
    pub measure: String,
    pub series: Vec<Label>,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Label {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggested {
    pub summary: String,
    pub suggestions: Vec<Suggestion>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    pub title: String,
    pub problem: String,
    pub impact: String,
    pub options: Vec<Choice>,
    pub recommended: usize,
    pub signals: Vec<CitedSignal>,
    pub runs: Vec<CitedRun>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub title: String,
    pub summary: String,
    pub impact: String,
    pub scope: String,
    pub risk: String,
    pub risk_level: String,
    pub brief: String,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedSignal {
    pub note: String,
    pub evidence: Evidence,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedRun {
    pub run_public_id: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Observed(Observed),
    Investigated(Investigated),
    Suggested(Suggested),
}

impl Answer {
    #[must_use]
    pub fn summary(&self) -> &str {
        match self {
            Self::Observed(observed) => &observed.summary,
            Self::Investigated(investigated) => &investigated.summary,
            Self::Suggested(suggested) => &suggested.summary,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidAnswer(&'static str);

impl std::fmt::Display for InvalidAnswer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for InvalidAnswer {}

pub fn parse(
    kind: database::types::analyses::AnalysisKind,
    json: &str,
) -> Result<Answer, InvalidAnswer> {
    if json.len() > RESULT_BYTES_MAX {
        return Err(InvalidAnswer("the result is over 64 KiB"));
    }
    let mismatch = |_| InvalidAnswer("the result doesn't match the schema");
    match kind {
        database::types::analyses::AnalysisKind::Observe => {
            let observed: Observed = serde_json::from_str(json).map_err(mismatch)?;
            if observed.probes.len() > PROBES_MAX {
                return Err(InvalidAnswer("the result has more than 8 probes"));
            }
            Ok(Answer::Observed(observed))
        },
        database::types::analyses::AnalysisKind::Investigate => {
            let investigated: Investigated = serde_json::from_str(json).map_err(mismatch)?;
            if investigated.insights.len() > INSIGHTS_MAX {
                return Err(InvalidAnswer("the result has more than 8 insights"));
            }
            if investigated.insights.iter().any(|insight| insight.evidence.len() > EVIDENCE_MAX) {
                return Err(InvalidAnswer("an insight has more than 8 pieces of evidence"));
            }
            Ok(Answer::Investigated(investigated))
        },
        database::types::analyses::AnalysisKind::Suggest => {
            let suggested: Suggested = serde_json::from_str(json).map_err(mismatch)?;
            if suggested.suggestions.len() > SUGGESTIONS_MAX {
                return Err(InvalidAnswer("the result has more than 5 suggestions"));
            }
            let cites_too_much = |suggestion: &Suggestion| {
                suggestion.signals.len() > CITED_MAX || suggestion.runs.len() > CITED_MAX
            };
            if suggested.suggestions.iter().any(cites_too_much) {
                return Err(InvalidAnswer("a suggestion cites more than 8 signals or runs"));
            }
            Ok(Answer::Suggested(suggested))
        },
    }
}

fn labels<T: Copy>(all: &[T], label: impl Fn(T) -> &'static str) -> Vec<&'static str> {
    all.iter().map(|value| label(*value)).collect()
}

fn evidence_schema() -> serde_json::Value {
    let measures = labels(
        database::types::analyses::EvidenceMeasure::ALL,
        database::types::analyses::EvidenceMeasure::label,
    );
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["result_id", "measure", "series", "value"],
        "properties": {
            "result_id": { "type": "string" },
            "measure": { "type": "string", "enum": measures },
            "series": { "type": "array", "items": {
                "type": "object",
                "additionalProperties": false,
                "required": ["name", "value"],
                "properties": {
                    "name": { "type": "string" },
                    "value": { "type": "string" }
                }
            } },
            "value": { "type": "number" }
        }
    })
}

fn suggested_schema() -> serde_json::Value {
    let levels = labels(
        database::types::loops::SuggestionLevel::ALL,
        database::types::loops::SuggestionLevel::label,
    );
    let option = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["title", "summary", "impact", "scope", "risk", "risk_level", "brief"],
        "properties": {
            "title": { "type": "string" },
            "summary": { "type": "string" },
            "impact": { "type": "string" },
            "scope": { "type": "string" },
            "risk": { "type": "string" },
            "risk_level": { "type": "string", "enum": levels },
            "brief": { "type": "string" }
        }
    });
    let signal = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["note", "evidence"],
        "properties": { "note": { "type": "string" }, "evidence": evidence_schema() }
    });
    let run = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["run_public_id", "note"],
        "properties": {
            "run_public_id": { "type": "string" },
            "note": { "type": "string" }
        }
    });
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary", "suggestions"],
        "properties": {
            "summary": { "type": "string" },
            "suggestions": { "type": "array", "maxItems": SUGGESTIONS_MAX, "items": {
                "type": "object",
                "additionalProperties": false,
                "required": [
                    "title", "problem", "impact", "options", "recommended", "signals", "runs"
                ],
                "properties": {
                    "title": { "type": "string" },
                    "problem": { "type": "string" },
                    "impact": { "type": "string", "enum": levels },
                    "options": {
                        "type": "array",
                        "minItems": database::queries::suggestions::OPTIONS_MIN,
                        "maxItems": OPTIONS_MAX,
                        "items": option
                    },
                    "recommended": {
                        "type": "integer", "minimum": 0, "maximum": OPTIONS_MAX - 1
                    },
                    "signals": { "type": "array", "maxItems": CITED_MAX, "items": signal },
                    "runs": { "type": "array", "maxItems": CITED_MAX, "items": run }
                }
            } }
        }
    })
}

#[must_use]
pub fn schema(kind: database::types::analyses::AnalysisKind) -> serde_json::Value {
    let severities = labels(
        database::types::observability::ProjectProbeSeverity::ALL,
        database::types::observability::ProjectProbeSeverity::label,
    );
    match kind {
        database::types::analyses::AnalysisKind::Observe => {
            let kinds = labels(
                database::types::observability::ProjectProbeKind::ALL,
                database::types::observability::ProjectProbeKind::label,
            );
            let comparators = labels(
                database::types::observability::ProbeThresholdComparator::ALL,
                database::types::observability::ProbeThresholdComparator::label,
            );
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["summary", "probes"],
                "properties": {
                    "summary": { "type": "string" },
                    "probes": { "type": "array", "maxItems": PROBES_MAX, "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": [
                            "name", "kind", "feed_public_id", "query", "threshold",
                            "window_seconds", "severity", "rationale"
                        ],
                        "properties": {
                            "name": { "type": "string" },
                            "kind": { "type": "string", "enum": kinds },
                            "feed_public_id": {
                                "anyOf": [{ "type": "null" }, { "type": "string" }]
                            },
                            "query": { "type": "string" },
                            "threshold": { "anyOf": [
                                { "type": "null" },
                                {
                                    "type": "object",
                                    "additionalProperties": false,
                                    "required": ["comparator", "value"],
                                    "properties": {
                                        "comparator": { "type": "string", "enum": comparators },
                                        "value": { "type": "number" }
                                    }
                                }
                            ] },
                            "window_seconds": {
                                "type": "integer", "minimum": 60, "maximum": 86_400
                            },
                            "severity": { "type": "string", "enum": severities },
                            "rationale": { "type": "string" }
                        }
                    } }
                }
            })
        },
        database::types::analyses::AnalysisKind::Investigate => {
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["summary", "insights"],
                "properties": {
                    "summary": { "type": "string" },
                    "insights": { "type": "array", "maxItems": INSIGHTS_MAX, "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["severity", "title", "summary", "action", "evidence"],
                        "properties": {
                            "severity": { "type": "string", "enum": severities },
                            "title": { "type": "string" },
                            "summary": { "type": "string" },
                            "action": { "type": "string" },
                            "evidence": {
                                "type": "array",
                                "maxItems": EVIDENCE_MAX,
                                "items": evidence_schema()
                            }
                        }
                    } }
                }
            })
        },
        database::types::analyses::AnalysisKind::Suggest => suggested_schema(),
    }
}
