pub const RESULT_BYTES_MAX: usize = 65_536;
pub const DESIGN_BYTES_MAX: usize = 262_144;

#[expect(clippy::as_conversions, reason = "a u16 to a usize, which widens, as `From` isn't const")]
const fn widened(count: u16) -> usize {
    count as usize
}

const PROBES_MAX: usize = widened(database::queries::analyses::PROPOSALS_PER_ANALYSIS_MAX);
const INSIGHTS_MAX: usize = widened(database::queries::analyses::INSIGHTS_PER_ANALYSIS_MAX);
const EVIDENCE_MAX: usize = widened(database::queries::analyses::EVIDENCE_PER_INSIGHT_MAX);
const SUGGESTIONS_MAX: usize = widened(database::queries::analyses::SUGGESTIONS_PER_ANALYSIS_MAX);
const OPTIONS_MIN: usize = database::queries::suggestions::OPTIONS_MIN;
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
    #[serde(default)]
    pub pages: Vec<CitedPage>,
    #[serde(default)]
    pub comparison: Vec<crate::tours::Compared>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedPage {
    pub page: usize,
    pub viewport: crate::designs::Viewport,
    pub note: String,
    pub item: Option<String>,
    pub measure: Option<PageValue>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageValue {
    pub name: String,
    pub value: f64,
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
    #[serde(default)]
    pub impact_level: Option<String>,
    #[serde(default)]
    pub scope_level: Option<String>,
    pub brief: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Goal {
    Lower,
    Higher,
}

impl From<Goal> for database::types::fixes::MetricGoal {
    fn from(goal: Goal) -> Self {
        match goal {
            Goal::Lower => Self::Lower,
            Goal::Higher => Self::Higher,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedSignal {
    pub note: String,
    #[serde(default)]
    pub goal: Option<Goal>,
    pub evidence: Evidence,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedRun {
    pub run_public_id: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Designed {
    pub summary: String,
    pub title: String,
    pub problem: String,
    pub impact: String,
    pub recommended: usize,
    pub variants: Vec<Variant>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    pub option: Choice,
    pub design: Markup,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Markup {
    pub rationale: String,
    pub improves: Vec<String>,
    pub html: String,
    pub css: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revised {
    pub summary: String,
    pub design: Markup,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Observed(Observed),
    Investigated(Investigated),
    Suggested(Suggested, Vec<crate::tours::Visited>),
    Designed(Designed, crate::designs::Page, Vec<database::queries::designs::NewVersion>),
    Revised(Revised, database::queries::designs::NewVersion),
}

impl Answer {
    #[must_use]
    pub fn summary(&self) -> &str {
        match self {
            Self::Observed(observed) => &observed.summary,
            Self::Investigated(investigated) => &investigated.summary,
            Self::Suggested(suggested, _) => &suggested.summary,
            Self::Designed(designed, ..) => &designed.summary,
            Self::Revised(revised, _) => &revised.summary,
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

fn versions<'a>(
    markups: impl ExactSizeIterator<Item = &'a Markup>,
    rendered: Vec<crate::designs::Rendered>,
) -> Result<Vec<database::queries::designs::NewVersion>, InvalidAnswer> {
    if markups.len() != rendered.len() {
        return Err(InvalidAnswer("not each variant was rendered"));
    }
    markups
        .zip(rendered)
        .map(|(markup, rendered)| version(markup, rendered))
        .collect::<Option<Vec<_>>>()
        .ok_or(InvalidAnswer("a variant isn't static HTML and CSS of a bounded size"))
}

fn version(
    markup: &Markup,
    rendered: crate::designs::Rendered,
) -> Option<database::queries::designs::NewVersion> {
    let code = |text: &str| -> Option<database::types::design::DesignCode> {
        let text = text.replace("\r\n", "\n");
        if sentinel::redact::redact(&text).count > 0 {
            return None;
        }
        text.trim().to_owned().try_into().ok()
    };
    if markup.html.trim().is_empty() || !crate::designs::is_static(&markup.html, &markup.css) {
        return None;
    }
    let findings = serde_json::to_value(&rendered.findings)
        .unwrap_or_else(|error| unreachable!("findings are text: {error}"));
    Some(database::queries::designs::NewVersion {
        rationale: crate::analyses::verify::prose(&markup.rationale)?,
        improves: crate::designs::improves(&markup.improves)?,
        html: code(&markup.html)?,
        css: code(&markup.css)?,
        findings_json: findings,
        screens: rendered.screens,
    })
}

pub fn parse(
    ask: &database::queries::analyses::Ask,
    json: &str,
    rendering: crate::designs::Rendering,
) -> Result<Answer, InvalidAnswer> {
    let is_design = matches!(
        ask,
        database::queries::analyses::Ask::Design { .. }
            | database::queries::analyses::Ask::Revise { .. }
    );
    if json.len() > if is_design { DESIGN_BYTES_MAX } else { RESULT_BYTES_MAX } {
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
        database::queries::analyses::Ask::Suggest { .. } => {
            let suggested: Suggested = serde_json::from_str(json).map_err(mismatch)?;
            if suggested.suggestions.len() > SUGGESTIONS_MAX {
                return Err(InvalidAnswer("the result has more than 5 suggestions"));
            }
            let cites_too_much = |suggestion: &Suggestion| {
                suggestion.signals.len() > CITED_MAX
                    || suggestion.runs.len() > CITED_MAX
                    || suggestion.pages.len() > CITED_MAX
            };
            if suggested.suggestions.iter().any(cites_too_much) {
                return Err(InvalidAnswer("a suggestion cites more than 8 signals, runs or pages"));
            }
            Ok(Answer::Suggested(suggested, rendering.visited))
        },
        database::queries::analyses::Ask::Design { .. } => {
            let designed: Designed = serde_json::from_str(json).map_err(mismatch)?;
            let count = designed.variants.len();
            if count != 0 && !(OPTIONS_MIN..=OPTIONS_MAX).contains(&count) {
                return Err(InvalidAnswer("a design has 2 or 3 variants, or none"));
            }
            let Some(page) = rendering.page else {
                return Err(InvalidAnswer("the page wasn't captured"));
            };
            let markups = designed.variants.iter().map(|variant| &variant.design);
            let versions = versions(markups, rendering.variants)?;
            Ok(Answer::Designed(designed, page, versions))
        },
        database::queries::analyses::Ask::Revise { .. } => {
            let revised: Revised = serde_json::from_str(json).map_err(mismatch)?;
            let versions = versions(std::iter::once(&revised.design), rendering.variants)?;
            let version =
                versions.into_iter().next().ok_or(InvalidAnswer("the variant wasn't rendered"))?;
            Ok(Answer::Revised(revised, version))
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
        database::types::loops::SuggestionLevel::ALL,
        database::types::loops::SuggestionLevel::label,
    )
}

fn option_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "title", "summary", "impact", "impact_level", "scope", "scope_level", "risk",
            "risk_level", "brief"
        ],
        "properties": {
            "title": { "type": "string" },
            "summary": { "type": "string" },
            "impact": { "type": "string" },
            "impact_level": { "type": "string", "enum": levels() },
            "scope": { "type": "string" },
            "scope_level": { "type": "string", "enum": levels() },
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

fn markup_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["rationale", "improves", "html", "css"],
        "properties": {
            "rationale": { "type": "string" },
            "improves": {
                "type": "array",
                "minItems": 1,
                "maxItems": crate::designs::GOALS.len(),
                "items": { "type": "string", "enum": crate::designs::GOALS }
            },
            "html": { "type": "string" },
            "css": { "type": "string" }
        }
    })
}

fn designed_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary", "title", "problem", "impact", "recommended", "variants"],
        "properties": {
            "summary": { "type": "string" },
            "title": { "type": "string" },
            "problem": { "type": "string" },
            "impact": { "type": "string", "enum": levels() },
            "recommended": { "type": "integer", "minimum": 0, "maximum": OPTIONS_MAX - 1 },
            "variants": { "type": "array", "maxItems": OPTIONS_MAX, "items": {
                "type": "object",
                "additionalProperties": false,
                "required": ["option", "design"],
                "properties": { "option": option_schema(), "design": markup_schema() }
            } }
        }
    })
}

fn revised_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary", "design"],
        "properties": { "summary": { "type": "string" }, "design": markup_schema() }
    })
}

fn cited_page_schema(pages: usize) -> serde_json::Value {
    let sizes = labels(
        database::types::design::DesignViewport::ALL,
        database::types::design::DesignViewport::label,
    );
    let measures = labels(
        database::types::loops::PageMeasure::ALL,
        database::types::loops::PageMeasure::label,
    );
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["page", "viewport", "note", "item", "measure"],
        "properties": {
            "page": { "type": "integer", "minimum": 0, "maximum": pages - 1 },
            "viewport": { "type": "string", "enum": sizes },
            "note": { "type": "string" },
            "item": { "anyOf": [{ "type": "null" }, { "type": "string" }] },
            "measure": { "anyOf": [
                { "type": "null" },
                {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["name", "value"],
                    "properties": {
                        "name": { "type": "string", "enum": measures },
                        "value": { "type": "number" }
                    }
                }
            ] }
        }
    })
}

fn comparison_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "array",
        "maxItems": crate::tours::COMPARED_MAX,
        "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["aspect", "ours", "theirs"],
            "properties": {
                "aspect": { "type": "string" },
                "ours": { "type": "string" },
                "theirs": { "type": "string" }
            }
        }
    })
}

fn suggested_schema(tour: &database::types::loops::Tour) -> serde_json::Value {
    let mut schema = data_schema();
    if tour.is_empty() {
        return schema;
    }
    let suggestion = &mut schema["properties"]["suggestions"]["items"];
    suggestion["properties"]["pages"] = serde_json::json!({
        "type": "array",
        "maxItems": CITED_MAX,
        "items": cited_page_schema(tour.pages().len())
    });
    suggestion["properties"]["comparison"] = comparison_schema();
    if let Some(required) = suggestion["required"].as_array_mut() {
        required.extend(["pages".into(), "comparison".into()]);
    }
    schema
}

fn data_schema() -> serde_json::Value {
    let signal = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["note", "goal", "evidence"],
        "properties": {
            "note": { "type": "string" },
            "goal": { "type": "string", "enum": ["lower", "higher"] },
            "evidence": evidence_schema()
        }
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
                    "impact": { "type": "string", "enum": levels() },
                    "options": options_schema(&option_schema()),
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

fn options_schema(option: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "type": "array",
        "minItems": OPTIONS_MIN,
        "maxItems": OPTIONS_MAX,
        "items": option
    })
}

fn insight_option_schema() -> serde_json::Value {
    let mut schema = option_schema();
    schema["required"] =
        serde_json::json!(["title", "summary", "impact", "scope", "risk", "risk_level", "brief"]);
    if let Some(properties) = schema["properties"].as_object_mut() {
        properties.remove("impact_level");
        properties.remove("scope_level");
    }
    schema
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
                    "options": options_schema(&insight_option_schema()),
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
        database::queries::analyses::Ask::Suggest { tour, .. } => suggested_schema(tour),
        database::queries::analyses::Ask::Design { .. } => designed_schema(),
        database::queries::analyses::Ask::Revise { .. } => revised_schema(),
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
