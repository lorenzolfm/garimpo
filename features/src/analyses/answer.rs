pub const RESULT_BYTES_MAX: usize = 65_536;

#[expect(clippy::as_conversions, reason = "a u16 to a usize, which widens, as `From` isn't const")]
const fn widened(count: u16) -> usize {
    count as usize
}

const PROBES_MAX: usize = widened(database::queries::analyses::PROPOSALS_PER_ANALYSIS_MAX);
const INSIGHTS_MAX: usize = widened(database::queries::analyses::INSIGHTS_PER_ANALYSIS_MAX);
const EVIDENCE_MAX: usize = widened(database::queries::analyses::EVIDENCE_PER_INSIGHT_MAX);
const OPTIONS_MIN: usize = database::queries::reviews::OPTIONS_MIN;
const OPTIONS_MAX: usize = widened(database::queries::reviews::OPTIONS_MAX);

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
    #[serde(default)]
    pub fix: Option<Fix>,
    #[serde(default)]
    pub solutions: Vec<sentinel::solution::Solution>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fix {
    pub title: String,
    pub brief: String,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Insight {
    pub severity: String,
    pub title: String,
    pub summary: String,
    pub importance: String,
    pub confidence: String,
    pub evidence: Vec<Evidence>,
    #[serde(default)]
    pub database_evidence: Vec<DatabaseEvidence>,
    pub options: Vec<Choice>,
    pub recommended: usize,
    pub tracked: Option<Tracked>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tracked {
    pub evidence: usize,
    pub better: String,
}

impl Insight {
    #[must_use]
    pub const fn cited(&self) -> usize {
        self.evidence.len() + self.database_evidence.len()
    }

    pub(super) fn cited_results(&self) -> impl Iterator<Item = &str> {
        let from_databases = self.database_evidence.iter().map(|cited| cited.result_id.as_str());
        self.evidence.iter().map(|cited| cited.result_id.as_str()).chain(from_databases)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatabaseEvidence {
    pub result_id: String,
    pub column: Option<String>,
    pub value: f64,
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

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Observed(Observed),
    Investigated(Investigated),
}

impl Answer {
    #[must_use]
    pub fn summary(&self) -> &str {
        match self {
            Self::Observed(observed) => &observed.summary,
            Self::Investigated(investigated) => &investigated.summary,
        }
    }
}

impl Choice {
    fn prose_mut(&mut self) -> [&mut String; 6] {
        [
            &mut self.title,
            &mut self.summary,
            &mut self.impact,
            &mut self.scope,
            &mut self.risk,
            &mut self.brief,
        ]
    }
}

impl Investigated {
    pub(crate) fn prose_mut(&mut self) -> Vec<&mut String> {
        let mut prose = vec![&mut self.summary];
        for insight in &mut self.insights {
            prose.extend([&mut insight.title, &mut insight.summary, &mut insight.importance]);
            prose.extend(insight.options.iter_mut().flat_map(Choice::prose_mut));
        }
        if let Some(fix) = &mut self.fix {
            prose.extend([&mut fix.title, &mut fix.brief]);
        }
        for solution in &mut self.solutions {
            let sentinel::solution::Solution { title, summary, plan, .. } = solution;
            let sentinel::solution::Plan {
                where_to_look,
                what_to_change,
                how_to_know_it_worked,
                what_not_to_touch,
            } = plan;
            prose.extend([title, summary, where_to_look, what_to_change]);
            prose.extend([how_to_know_it_worked, what_not_to_touch]);
        }
        prose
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

pub fn parse(ask: &database::queries::analyses::Ask, json: &str) -> Result<Answer, InvalidAnswer> {
    if json.len() > RESULT_BYTES_MAX {
        return Err(InvalidAnswer("the result is too long"));
    }
    let mismatch = |_| InvalidAnswer("the result doesn't match the schema");
    let has_choice =
        |insight: &Insight| (OPTIONS_MIN..=OPTIONS_MAX).contains(&insight.options.len());
    match ask {
        database::queries::analyses::Ask::Observe => {
            let observed: Observed = serde_json::from_str(json).map_err(mismatch)?;
            if observed.probes.len() > PROBES_MAX {
                return Err(InvalidAnswer("the result has more than 8 probes"));
            }
            Ok(Answer::Observed(observed))
        },
        database::queries::analyses::Ask::Review | database::queries::analyses::Ask::Explain(_) => {
            let investigated: Investigated = serde_json::from_str(json).map_err(mismatch)?;
            if investigated.insights.len() > INSIGHTS_MAX {
                return Err(InvalidAnswer("the result has more than 8 insights"));
            }
            if investigated.insights.iter().any(|insight| insight.cited() > EVIDENCE_MAX) {
                return Err(InvalidAnswer("an insight has more than 8 pieces of evidence"));
            }
            if !investigated.insights.iter().all(has_choice) {
                return Err(InvalidAnswer("an insight has 2 or 3 options"));
            }
            Ok(Answer::Investigated(investigated))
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

fn levels() -> Vec<&'static str> {
    labels(
        database::types::analyses::SolutionLevel::ALL,
        database::types::analyses::SolutionLevel::label,
    )
}

fn option_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "title", "summary", "impact", "scope", "risk",
            "risk_level", "brief"
        ],
        "properties": {
            "title": { "type": "string" },
            "summary": { "type": "string" },
            "impact": { "type": "string" },
            "scope": { "type": "string" },
            "risk": { "type": "string" },
            "risk_level": { "type": "string", "enum": levels() },
            "brief": { "type": "string" }
        }
    })
}

fn solution_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "title", "summary", "impact", "scope", "risk", "where_to_look", "what_to_change",
            "how_to_know_it_worked", "what_not_to_touch", "evidence", "checks"
        ],
        "properties": {
            "title": { "type": "string" },
            "summary": { "type": "string" },
            "impact": { "type": "string", "enum": levels() },
            "scope": { "type": "string", "enum": levels() },
            "risk": { "type": "string", "enum": levels() },
            "where_to_look": { "type": "string" },
            "what_to_change": { "type": "string" },
            "how_to_know_it_worked": { "type": "string" },
            "what_not_to_touch": { "type": "string" },
            "evidence": {
                "type": "array",
                "minItems": 1,
                "maxItems": sentinel::solution::CITATIONS_MAX,
                "items": { "type": "string" }
            },
            "checks": {
                "type": "array",
                "maxItems": sentinel::check::PROPOSALS_MAX,
                "items": check_schema()
            }
        }
    })
}

fn check_schema() -> serde_json::Value {
    let sources = labels(&sentinel::check::Source::ALL, sentinel::check::Source::label);
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["title", "source", "query", "comparison", "threshold"],
        "properties": {
            "title": { "type": "string" },
            "source": { "type": "string", "enum": sources },
            "query": { "type": "string" },
            "comparison": {
                "type": "string",
                "enum": [">", ">=", "<", "<="]
            },
            "threshold": { "type": "number" }
        }
    })
}

fn options_schema(option: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "type": "array",
        "minItems": OPTIONS_MIN,
        "maxItems": OPTIONS_MAX,
        "items": option
    })
}

fn tracked_schema() -> serde_json::Value {
    let directions = labels(
        database::types::analyses::BetterDirection::ALL,
        database::types::analyses::BetterDirection::label,
    );
    serde_json::json!({ "anyOf": [
        { "type": "null" },
        {
            "type": "object",
            "additionalProperties": false,
            "required": ["evidence", "better"],
            "properties": {
                "evidence": { "type": "integer", "minimum": 0, "maximum": EVIDENCE_MAX - 1 },
                "better": { "type": "string", "enum": directions }
            }
        }
    ] })
}

fn investigated_schema(severities: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary", "insights"],
        "properties": {
            "summary": { "type": "string" },
            "insights": { "type": "array", "maxItems": INSIGHTS_MAX, "items": {
                "type": "object",
                "additionalProperties": false,
                "required": [
                    "severity", "title", "summary", "importance", "confidence", "evidence",
                    "database_evidence", "options", "recommended", "tracked"
                ],
                "properties": {
                    "severity": { "type": "string", "enum": severities },
                    "title": { "type": "string" },
                    "summary": { "type": "string" },
                    "importance": { "type": "string" },
                    "confidence": { "type": "string", "enum": levels() },
                    "options": options_schema(&option_schema()),
                    "recommended": {
                        "type": "integer", "minimum": 0, "maximum": OPTIONS_MAX - 1
                    },
                    "tracked": tracked_schema(),
                    "evidence": {
                        "type": "array",
                        "maxItems": EVIDENCE_MAX,
                        "items": evidence_schema()
                    },
                    "database_evidence": {
                        "type": "array",
                        "maxItems": EVIDENCE_MAX,
                        "items": {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["result_id", "column", "value"],
                            "properties": {
                                "result_id": { "type": "string" },
                                "column": {
                                    "anyOf": [{ "type": "null" }, { "type": "string" }]
                                },
                                "value": { "type": "number" }
                            }
                        }
                    }
                }
            } }
        }
    })
}

#[must_use]
pub fn schema(ask: &database::queries::analyses::Ask) -> serde_json::Value {
    let severities = labels(
        database::types::observability::ProjectProbeSeverity::ALL,
        database::types::observability::ProjectProbeSeverity::label,
    );
    match ask {
        database::queries::analyses::Ask::Observe => {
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
        database::queries::analyses::Ask::Review => investigated_schema(&severities),
        database::queries::analyses::Ask::Explain(_) => {
            let mut schema = investigated_schema(&severities);
            schema["required"] = serde_json::json!(["summary", "insights", "solutions"]);
            schema["properties"]["solutions"] = serde_json::json!({
                "type": "array",
                "maxItems": sentinel::solution::SOLUTIONS_MAX,
                "items": solution_schema()
            });
            schema
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_text_of_a_solution_is_compared_with_the_logs() {
        let mut found: super::Investigated = serde_json::from_value(serde_json::json!({
            "summary": "found",
            "insights": [],
            "solutions": [{
                "title": "title",
                "summary": "summary",
                "impact": "high",
                "scope": "low",
                "risk": "low",
                "where_to_look": "where",
                "what_to_change": "what",
                "how_to_know_it_worked": "how",
                "what_not_to_touch": "not",
                "evidence": ["id"],
            }],
        }))
        .unwrap();
        let texts: Vec<&str> = found.prose_mut().into_iter().map(|text| text.as_str()).collect();
        assert_eq!(texts, ["found", "title", "summary", "where", "what", "how", "not"]);
    }
}
