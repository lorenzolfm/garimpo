use sha2::Digest as _;

pub const TOLERANCE: f64 = 0.05;
pub const OPEN_PROPOSALS_MAX: usize = 32;
pub const OPEN_INSIGHTS_MAX: usize = 100;

const ABSOLUTE_TOLERANCE: f64 = 1e-9;
const UNTITLED: &str = "untitled";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

#[derive(Debug, Clone, PartialEq)]
pub struct Verified {
    pub summary: database::types::analyses::AnalystProse,
    pub proposals: Vec<database::queries::analyses::NewProposal>,
    pub insights: Vec<database::queries::analyses::NewInsight>,
    pub suggestions: Vec<database::queries::suggestions::NewSuggestion>,
    pub revision: Option<database::queries::designs::NewVersion>,
    pub design_system: Option<DesignSystem>,
    pub fix: Option<database::queries::analyses::Fix>,
    pub solutions: Option<Vec<sentinel::solution::Solution>>,
    pub rejected: Vec<database::queries::analyses::Rejected>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignSystem {
    pub url: database::types::loops::ContextUrl,
    pub text: database::types::loops::LoopText,
}

enum Verdict<T> {
    Accepted(T),
    Rejected(database::types::analyses::AnalysisRejection),
    Unavailable,
}

fn printable(text: &str, keeps_lines: bool) -> String {
    let redacted = sentinel::redact::redact(text.trim()).text;
    redacted
        .chars()
        .map(|found| match found {
            '\n' | '\t' if keeps_lines => found,
            _ if found.is_control() => ' ',
            _ => found,
        })
        .collect()
}

fn clipped(mut text: String, bytes_max: usize) -> String {
    text.truncate(text.floor_char_boundary(bytes_max));
    text
}

pub(crate) fn prose(text: &str) -> Option<database::types::analyses::AnalystProse> {
    let text = printable(text, true);
    clipped(text, database::types::analyses::ANALYST_PROSE_BYTES_MAX).try_into().ok()
}

fn brief(text: &str) -> Option<database::types::loops::LoopText> {
    let text = printable(text, true);
    clipped(text, database::types::loops::LOOP_TEXT_BYTES_MAX).try_into().ok()
}

fn title(text: &str) -> Option<database::types::insights::InsightTitle> {
    let text = clipped(printable(text, false), database::types::insights::INSIGHT_TITLE_BYTES_MAX);
    database::types::insights::InsightTitle::parse(text).ok()
}

fn design_system_title(
    url: &database::types::loops::ContextUrl,
) -> database::types::loops::LoopName {
    let address = url.trim_start_matches("https://").split(['?', '#']).next().unwrap_or_default();
    let title = clipped(
        printable(&format!("Design system of {address}"), false),
        database::types::loops::LOOP_NAME_BYTES_MAX,
    );
    title.trim_end().try_into().unwrap_or_else(|error| unreachable!("a short line: {error}"))
}

fn title_or_untitled(text: &str) -> database::types::insights::InsightTitle {
    title(text).unwrap_or_else(|| {
        database::types::insights::InsightTitle::parse(UNTITLED.to_owned())
            .unwrap_or_else(|error| unreachable!("a short word is a title: {error}"))
    })
}

fn same_words(text: &str) -> String {
    let words: Vec<String> = text
        .split(|found: char| !found.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    words.join(" ")
}

fn refused<T>(refusal: &crate::signals::Refusal) -> Verdict<T> {
    tracing::info!(%refusal, "a query of an analysis was refused");
    match refusal {
        crate::signals::Refusal::Query(_) | crate::signals::Refusal::NoMappedService => {
            Verdict::Rejected(database::types::analyses::AnalysisRejection::OutOfScope)
        },
        crate::signals::Refusal::Feed(_)
        | crate::signals::Refusal::FeedOfAnotherType(_)
        | crate::signals::Refusal::Rejected(_)
        | crate::signals::Refusal::TooLarge => {
            Verdict::Rejected(database::types::analyses::AnalysisRejection::Invalid)
        },
        crate::signals::Refusal::NoMapping
        | crate::signals::Refusal::MappingDisabled
        | crate::signals::Refusal::DataSourceDisabled
        | crate::signals::Refusal::TokenUnreadable
        | crate::signals::Refusal::DataSource(_) => Verdict::Unavailable,
    }
}

struct Draft {
    name: database::types::sentinel::SentinelProbeName,
    trial: crate::signals::Trial,
    kind: database::types::observability::ProjectProbeKind,
    severity: database::types::observability::ProjectProbeSeverity,
    rationale: database::types::analyses::AnalystProse,
}

fn draft(probe: &crate::analyses::answer::Probe) -> Option<Draft> {
    let kind: database::types::observability::ProjectProbeKind = probe.kind.parse().ok()?;
    let threshold = match &probe.threshold {
        None => None,
        Some(given) => {
            let comparator = database::types::observability::ProbeThresholdComparator::parse_input(
                &given.comparator,
            );
            let comparator = comparator.ok()?;
            let parsed =
                database::types::observability::ProbeThreshold::try_new(comparator, given.value);
            Some(parsed.ok()?)
        },
    };
    let feed = match &probe.feed_public_id {
        None => crate::observability::FeedChoice::Default,
        Some(raw) => crate::observability::FeedChoice::PublicId(raw.parse().ok()?),
    };
    let query = probe.query.trim();
    let fits = match kind {
        database::types::observability::ProjectProbeKind::Metrics => threshold.is_some(),
        database::types::observability::ProjectProbeKind::Logs => {
            threshold.is_none() && !query.is_empty()
        },
        database::types::observability::ProjectProbeKind::Traces => {
            let limit = f64::from(crate::signals::TRACES_SAMPLED_MAX);
            threshold.is_some_and(|threshold| (0.0..limit).contains(&threshold.value()))
        },
    };
    if !fits || sentinel::redact::redact(query).count > 0 {
        return None;
    }
    let window_seconds =
        database::types::observability::ObservabilityWindowSeconds::new(probe.window_seconds);
    Some(Draft {
        name: probe.name.parse().ok()?,
        trial: crate::signals::Trial {
            kind: crate::signals::SignalKind::of(kind),
            feed,
            query: query.to_owned().try_into().ok()?,
            threshold,
            window_seconds: window_seconds.ok()?,
        },
        kind,
        severity: probe.severity.parse().ok()?,
        rationale: prose(&probe.rationale)?,
    })
}

fn count(points: u32) -> i32 {
    i32::try_from(points).unwrap_or_else(|_| unreachable!("a backtest has a few hundred points"))
}

async fn verify_probe(
    garimpo: crate::signals::Garimpo<'_>,
    project_id: database::types::ProjectId,
    known: &database::queries::analyses::Known,
    probe: &crate::analyses::answer::Probe,
    now: time::OffsetDateTime,
) -> Result<Verdict<database::queries::analyses::NewProposal>, database::Error> {
    let reject = |reason| Ok(Verdict::Rejected(reason));
    let Some(draft) = draft(probe) else {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    };
    if known.probe_names.contains(&draft.name) {
        return reject(database::types::analyses::AnalysisRejection::Duplicate);
    }
    let tried = crate::signals::backtest(garimpo, project_id, &draft.trial, now).await?;
    let tried = match tried {
        crate::signals::Outcome::Read(tried) => tried,
        crate::signals::Outcome::Refused(refusal) => return Ok(refused(&refusal)),
    };
    if !tried.has_data() {
        return reject(database::types::analyses::AnalysisRejection::NoData);
    }
    if tried.fires_on_most() {
        return reject(database::types::analyses::AnalysisRejection::AlwaysFiring);
    }
    let query =
        database::types::observability::ObservabilityProbeQuery::parse(tried.scoped_query.clone());
    let Ok(query) = query else {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    };
    if known.probe_queries.contains(&query) {
        return reject(database::types::analyses::AnalysisRejection::Duplicate);
    }
    let spec = database::types::observability::ValidatedProbeSpec::try_new(
        draft.kind,
        draft.trial.kind.feed_type(),
        query,
        draft.trial.threshold,
        draft.trial.window_seconds,
        draft.severity,
    );
    let Ok(spec) = spec else {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    };
    Ok(Verdict::Accepted(database::queries::analyses::NewProposal {
        name: draft.name,
        feed_id: tried.feed_id,
        spec,
        rationale: draft.rationale,
        points_evaluated: count(tried.points_evaluated)
            .try_into()
            .unwrap_or_else(|_| unreachable!("a backtest with data evaluated a point")),
        points_fired: count(tried.points_fired)
            .try_into()
            .unwrap_or_else(|_| unreachable!("a count isn't negative")),
        points_json: serde_json::json!(tried.points),
    }))
}

#[must_use]
pub fn reproduces(cited: f64, observed: f64) -> bool {
    if !cited.is_finite() || !observed.is_finite() {
        return false;
    }
    let allowed = (cited.abs().max(observed.abs()) * TOLERANCE).max(ABSOLUTE_TOLERANCE);
    (cited - observed).abs() <= allowed
}

fn series_text(labels: &crate::signals::Labels) -> String {
    let pairs: Vec<String> =
        labels.iter().map(|(name, value)| format!("{name}={value:?}")).collect();
    format!("{{{}}}", pairs.join(", "))
}

async fn verify_evidence(
    garimpo: crate::signals::Garimpo<'_>,
    project_id: database::types::ProjectId,
    results: &[database::queries::signal_queries::Recorded],
    cited: &crate::analyses::answer::Evidence,
) -> Result<Verdict<database::queries::analyses::NewEvidence>, database::Error> {
    let reject = |reason| Ok(Verdict::Rejected(reason));
    let measure = database::types::analyses::EvidenceMeasure::ALL
        .iter()
        .copied()
        .find(|measure| measure.label() == cited.measure);
    let Some(measure) = measure else {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    };
    let found = results.iter().find(|result| result.public_id.to_string() == cited.result_id);
    let Some(result) = found else {
        return reject(database::types::analyses::AnalysisRejection::UnknownResult);
    };
    if !measure.measures(result.kind) {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    }
    let labels: crate::signals::Labels =
        cited.series.iter().map(|label| (label.name.clone(), label.value.clone())).collect();
    let citation = crate::signals::Citation { result, measure, series: &labels };
    let measured = crate::signals::measure_again(garimpo, project_id, citation).await?;
    let measurement = match measured {
        crate::signals::Outcome::Read(measurement) => measurement,
        crate::signals::Outcome::Refused(refusal) => return Ok(refused(&refusal)),
    };
    let crate::signals::Measurement { value, points, feed_id, scoped_query, .. } = measurement;
    let Some(observed_value) = value.filter(|observed| reproduces(cited.value, *observed)) else {
        return reject(database::types::analyses::AnalysisRejection::ValueNotReproduced);
    };
    let series = match result.kind {
        database::types::observability::ProjectProbeKind::Metrics => {
            let text = printable(&series_text(&labels), false);
            let text = clipped(text, database::types::analyses::ANALYST_SERIES_BYTES_MAX);
            Some(text.try_into().unwrap_or_else(|error| unreachable!("printable: {error}")))
        },
        database::types::observability::ProjectProbeKind::Logs
        | database::types::observability::ProjectProbeKind::Traces => None,
    };
    Ok(Verdict::Accepted(database::queries::analyses::NewEvidence {
        result_id: result.public_id,
        kind: result.kind,
        query: result.query.clone(),
        window_start: result.window_start,
        window_end: result.window_end,
        step_seconds: result.step_seconds,
        measure,
        series,
        cited_value: cited.value,
        observed_value,
        feed_id,
        scoped_query: database::types::observability::ObservabilityProbeQuery::parse(scoped_query)
            .ok(),
        labels_json: serde_json::json!(labels),
        points_json: serde_json::json!(points),
    }))
}

fn unread<T>(refusal: &crate::integrations::Refusal) -> Verdict<T> {
    tracing::info!(%refusal, "a database query of an analysis was refused");
    match refusal {
        crate::integrations::Refusal::Unread(crate::integrations::Unread::Failed(_)) => {
            Verdict::Unavailable
        },
        crate::integrations::Refusal::NotConfigured(_)
        | crate::integrations::Refusal::NotAllowed(_) => {
            Verdict::Rejected(database::types::analyses::AnalysisRejection::OutOfScope)
        },
        crate::integrations::Refusal::Unread(crate::integrations::Unread::Refused(_))
        | crate::integrations::Refusal::NoSavedQuery(_)
        | crate::integrations::Refusal::Invalid(_)
        | crate::integrations::Refusal::Spent { .. }
        | crate::integrations::Refusal::Signal(_)
        | crate::integrations::Refusal::Value(_) => {
            Verdict::Rejected(database::types::analyses::AnalysisRejection::Invalid)
        },
    }
}

async fn verify_database_evidence(
    integrations: Option<crate::integrations::Integrations<'_>>,
    asker: crate::signals::Asker,
    reads: &[database::queries::integration_reads::Recorded],
    cited: &crate::analyses::answer::DatabaseEvidence,
) -> Result<Verdict<database::queries::analyses::NewDatabaseEvidence>, database::Error> {
    let reject = |reason| Ok(Verdict::Rejected(reason));
    let Some(integrations) = integrations else {
        return reject(database::types::analyses::AnalysisRejection::OutOfScope);
    };
    let Ok(column) = cited
        .column
        .as_deref()
        .map(database::types::integrations::DatabaseColumnName::try_from)
        .transpose()
    else {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    };
    let found = reads.iter().find(|read| read.public_id.to_string() == cited.result_id);
    let Some(read) = found else {
        return reject(database::types::analyses::AnalysisRejection::UnknownResult);
    };
    let name = column.as_ref().map(database::types::integrations::DatabaseColumnName::as_str);
    let measured =
        crate::integrations::measure_again(integrations, asker, read, name, cited.value).await?;
    let observed = match measured {
        crate::integrations::Outcome::Read(observed) => observed,
        crate::integrations::Outcome::Refused(refusal) => return Ok(unread(&refusal)),
    };
    let Some(observed_value) = observed.filter(|observed| reproduces(cited.value, *observed))
    else {
        return reject(database::types::analyses::AnalysisRejection::ValueNotReproduced);
    };
    Ok(Verdict::Accepted(database::queries::analyses::NewDatabaseEvidence {
        result_id: read.public_id,
        saved_query: read.saved_query.clone(),
        query: read.request.clone(),
        asked_at: read.asked_at,
        column,
        cited_value: cited.value,
        observed_value,
    }))
}

fn fingerprint(
    evidence: &[database::queries::analyses::NewEvidence],
    database_evidence: &[database::queries::analyses::NewDatabaseEvidence],
) -> database::types::Sha256Digest {
    let from_databases = database_evidence.iter().map(|cited| {
        let column = cited.column.as_ref().map_or("", |column| column.as_str());
        [
            database::types::integrations::IntegrationKind::Postgres.label(),
            cited.query.as_str(),
            "value",
            column,
        ]
    });
    let facts: std::collections::BTreeSet<[&str; 4]> = evidence
        .iter()
        .map(|cited| {
            let series = cited.series.as_ref().map_or("", |series| series.as_str());
            [cited.kind.label(), cited.query.as_str(), cited.measure.label(), series]
        })
        .chain(from_databases)
        .collect();
    let mut hasher = sha2::Sha256::new();
    for text in facts.iter().flatten() {
        hasher.update(text.as_bytes());
        hasher.update([0]);
    }
    let digest: [u8; database::types::SHA256_BYTES] = hasher.finalize().into();
    digest.into()
}

struct Cited {
    results: Vec<database::queries::signal_queries::Recorded>,
    reads: Vec<database::queries::integration_reads::Recorded>,
}

fn tracked(
    given: &crate::analyses::answer::Tracked,
    evidence_count: usize,
) -> Option<database::queries::analyses::Tracked> {
    let better = database::types::analyses::BetterDirection::ALL
        .iter()
        .copied()
        .find(|better| better.label() == given.better)?;
    let evidence = given.evidence;
    (evidence < evidence_count).then_some(database::queries::analyses::Tracked { evidence, better })
}

async fn verify_insight(
    sources: Sources<'_>,
    asker: crate::signals::Asker,
    known: &database::queries::analyses::Known,
    cited: &Cited,
    insight: &crate::analyses::answer::Insight,
) -> Result<Verdict<database::queries::analyses::NewInsight>, database::Error> {
    let reject = |reason| Ok(Verdict::Rejected(reason));
    if insight.cited() == 0 {
        return reject(database::types::analyses::AnalysisRejection::CitesNothing);
    }
    let options: Option<Vec<_>> = insight.options.iter().map(choice).collect();
    let (
        Some(title),
        Some(summary),
        Some(importance),
        Some(confidence),
        Some(options),
        Ok(tracked),
        Ok(severity),
    ) = (
        title(&insight.title),
        prose(&insight.summary),
        prose(&insight.importance),
        level(&insight.confidence),
        options,
        insight
            .tracked
            .as_ref()
            .map(|given| tracked(given, insight.evidence.len()).ok_or(given))
            .transpose(),
        insight.severity.parse::<database::types::observability::ProjectProbeSeverity>(),
    )
    else {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    };
    if insight.recommended >= options.len() {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    }
    let words = same_words(title.as_str());
    if known.insight_titles.iter().any(|open| same_words(open.as_str()) == words) {
        return reject(database::types::analyses::AnalysisRejection::Duplicate);
    }
    let mut evidence = Vec::with_capacity(insight.evidence.len());
    for given in &insight.evidence {
        let project_id = asker.project_id;
        match verify_evidence(sources.garimpo, project_id, &cited.results, given).await? {
            Verdict::Accepted(accepted) => evidence.push(accepted),
            Verdict::Rejected(reason) => return reject(reason),
            Verdict::Unavailable => return Ok(Verdict::Unavailable),
        }
    }
    let mut database_evidence = Vec::with_capacity(insight.database_evidence.len());
    for given in &insight.database_evidence {
        match verify_database_evidence(sources.integrations, asker, &cited.reads, given).await? {
            Verdict::Accepted(accepted) => database_evidence.push(accepted),
            Verdict::Rejected(reason) => return reject(reason),
            Verdict::Unavailable => return Ok(Verdict::Unavailable),
        }
    }
    let fingerprint = fingerprint(&evidence, &database_evidence);
    if known.insight_fingerprints.contains(&fingerprint) {
        return reject(database::types::analyses::AnalysisRejection::Duplicate);
    }
    Ok(Verdict::Accepted(database::queries::analyses::NewInsight {
        severity,
        title,
        summary,
        importance,
        confidence,
        options,
        recommended: insight.recommended,
        tracked,
        fingerprint,
        evidence,
        database_evidence,
    }))
}

fn cited_ids(answer: &crate::analyses::answer::Answer) -> Vec<database::types::Uuidv7> {
    let result_ids: Vec<&String> = match answer {
        crate::analyses::answer::Answer::Observed(_)
        | crate::analyses::answer::Answer::Designed(..)
        | crate::analyses::answer::Answer::Revised(..) => Vec::new(),
        crate::analyses::answer::Answer::Investigated(investigated) => investigated
            .insights
            .iter()
            .flat_map(|insight| {
                let from_databases = insight.database_evidence.iter().map(|cited| &cited.result_id);
                insight.evidence.iter().map(|cited| &cited.result_id).chain(from_databases)
            })
            .collect(),
        crate::analyses::answer::Answer::Suggested(suggested, _) => suggested
            .suggestions
            .iter()
            .flat_map(|suggestion| &suggestion.signals)
            .map(|signal| &signal.evidence.result_id)
            .collect(),
    };
    let cited: std::collections::BTreeSet<database::types::Uuidv7> =
        result_ids.iter().filter_map(|result_id| result_id.parse().ok()).collect();
    cited.into_iter().collect()
}

fn cited_run_ids(answer: &crate::analyses::answer::Answer) -> Vec<database::types::Uuidv7> {
    let crate::analyses::answer::Answer::Suggested(suggested, _) = answer else {
        return Vec::new();
    };
    let cited: std::collections::BTreeSet<database::types::Uuidv7> = suggested
        .suggestions
        .iter()
        .flat_map(|suggestion| &suggestion.runs)
        .filter_map(|run| run.run_public_id.parse().ok())
        .collect();
    cited.into_iter().collect()
}

#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub garimpo: crate::signals::Garimpo<'a>,
    pub integrations: Option<crate::integrations::Integrations<'a>>,
}

struct Suggested {
    titles: Vec<database::types::insights::InsightTitle>,
    new: u32,
}

async fn suggested(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    loop_id: Option<database::types::LoopId>,
) -> Result<Suggested, database::Error> {
    let Some(loop_id) = loop_id else {
        return Ok(Suggested { titles: Vec::new(), new: 0 });
    };
    Ok(Suggested {
        titles: database::queries::suggestions::titles_of_project(connection, project_id).await?,
        new: database::queries::suggestions::count_new(connection, loop_id).await?,
    })
}

impl Suggested {
    fn refusal(
        &self,
        title: &database::types::insights::InsightTitle,
    ) -> Option<database::types::analyses::AnalysisRejection> {
        let words = same_words(title.as_str());
        if self.titles.iter().any(|earlier| same_words(earlier.as_str()) == words) {
            return Some(database::types::analyses::AnalysisRejection::Duplicate);
        }
        (self.new >= database::queries::suggestions::NEW_PER_LOOP_MAX)
            .then_some(database::types::analyses::AnalysisRejection::TooMany)
    }

    fn add(&mut self, title: &database::types::insights::InsightTitle) {
        self.titles.push(title.clone());
        self.new += 1;
    }
}

fn choice(
    choice: &crate::analyses::answer::Choice,
) -> Option<database::queries::suggestions::SuggestedOption> {
    Some(database::queries::suggestions::SuggestedOption {
        title: title(&choice.title)?,
        summary: prose(&choice.summary)?,
        impact: prose(&choice.impact)?,
        scope: prose(&choice.scope)?,
        risk: prose(&choice.risk)?,
        risk_level: level(&choice.risk_level)?,
        impact_level: optional_level(choice.impact_level.as_deref())?,
        scope_level: optional_level(choice.scope_level.as_deref())?,
        brief: brief(&choice.brief)?,
    })
}

#[expect(clippy::option_option, reason = "an older analyst gives no level, which is no mistake")]
fn optional_level(label: Option<&str>) -> Option<Option<database::types::loops::SuggestionLevel>> {
    label.map_or(Some(None), |label| level(label).map(Some))
}

fn level(label: &str) -> Option<database::types::loops::SuggestionLevel> {
    database::types::loops::SuggestionLevel::ALL
        .iter()
        .copied()
        .find(|level| level.label() == label)
}

struct Grounds<'a> {
    project_id: database::types::ProjectId,
    results: &'a [database::queries::signal_queries::Recorded],
    runs: &'a [database::queries::suggestions::RunRef],
    tour: &'a database::types::loops::Tour,
    visited: &'a [crate::tours::Visited],
    template: Option<&'static crate::loops::templates::Template>,
}

fn verify_page(
    grounds: &Grounds<'_>,
    cited: &crate::analyses::answer::CitedPage,
) -> Result<database::queries::tours::CitedPage, database::types::analyses::AnalysisRejection> {
    let viewport = cited.viewport.into();
    let at = grounds.tour.pages().get(cited.page);
    let visited = grounds.visited.iter().find(|visited| visited.page() == cited.page);
    let screen = visited.and_then(|visited| visited.screen(viewport));
    let (Some(at), Some(visited), Some(screen)) = (at, visited, screen) else {
        return Err(database::types::analyses::AnalysisRejection::UnknownResult);
    };
    let note = prose(&cited.note).ok_or(database::types::analyses::AnalysisRejection::Invalid)?;
    let finding_json = match &cited.item {
        None => None,
        Some(id) => {
            let item = visited.item(id);
            Some(item.ok_or(database::types::analyses::AnalysisRejection::UnknownResult)?.json())
        },
    };
    let measured = match &cited.measure {
        None => None,
        Some(value) => {
            let measure = database::types::loops::PageMeasure::ALL
                .iter()
                .copied()
                .find(|measure| measure.label() == value.name)
                .ok_or(database::types::analyses::AnalysisRejection::Invalid)?;
            let observed = visited
                .measure(viewport, measure)
                .filter(|observed| reproduces(value.value, *observed))
                .ok_or(database::types::analyses::AnalysisRejection::ValueNotReproduced)?;
            Some(database::queries::tours::Measured { measure, cited: value.value, observed })
        },
    };
    Ok(database::queries::tours::CitedPage { at: at.clone(), screen, note, finding_json, measured })
}

async fn verify_suggestion(
    garimpo: crate::signals::Garimpo<'_>,
    earlier: &Suggested,
    grounds: &Grounds<'_>,
    suggestion: &crate::analyses::answer::Suggestion,
) -> Result<Verdict<database::queries::suggestions::NewSuggestion>, database::Error> {
    let reject = |reason| Ok(Verdict::Rejected(reason));
    if suggestion.signals.is_empty() && suggestion.runs.is_empty() && suggestion.pages.is_empty() {
        return reject(database::types::analyses::AnalysisRejection::CitesNothing);
    }
    let options: Option<Vec<_>> = suggestion.options.iter().map(choice).collect();
    let (Some(title), Some(problem), Some(impact), Some(options)) =
        (title(&suggestion.title), prose(&suggestion.problem), level(&suggestion.impact), options)
    else {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    };
    let counts = database::queries::suggestions::OPTIONS_MIN
        ..=usize::from(database::queries::suggestions::OPTIONS_MAX);
    if !counts.contains(&options.len()) || suggestion.recommended >= options.len() {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    }
    if let Some(reason) = earlier.refusal(&title) {
        return reject(reason);
    }
    let mut runs = Vec::with_capacity(suggestion.runs.len());
    for cited in &suggestion.runs {
        let found =
            grounds.runs.iter().find(|run| run.public_id.to_string() == cited.run_public_id);
        let Some(run) = found else {
            return reject(database::types::analyses::AnalysisRejection::UnknownResult);
        };
        let Some(note) = prose(&cited.note) else {
            return reject(database::types::analyses::AnalysisRejection::Invalid);
        };
        runs.push(database::queries::suggestions::CitedRun { run_id: run.id, note });
    }
    let mut pages = Vec::with_capacity(suggestion.pages.len());
    for cited in &suggestion.pages {
        match verify_page(grounds, cited) {
            Ok(accepted) => pages.push(accepted),
            Err(reason) => return reject(reason),
        }
    }
    let Some(comparison_json) = crate::tours::comparison(&suggestion.comparison) else {
        return reject(database::types::analyses::AnalysisRejection::Invalid);
    };
    let mut signals = Vec::with_capacity(suggestion.signals.len());
    for cited in &suggestion.signals {
        let Some(note) = prose(&cited.note) else {
            return reject(database::types::analyses::AnalysisRejection::Invalid);
        };
        let verdict =
            verify_evidence(garimpo, grounds.project_id, grounds.results, &cited.evidence).await?;
        let evidence = match verdict {
            Verdict::Accepted(evidence) => evidence,
            Verdict::Rejected(reason) => return reject(reason),
            Verdict::Unavailable => return Ok(Verdict::Unavailable),
        };
        signals.push(database::queries::suggestions::SignalEvidence {
            note,
            result_id: evidence.result_id,
            kind: evidence.kind,
            query: evidence.query,
            window_start: evidence.window_start,
            window_end: evidence.window_end,
            measure: evidence.measure,
            series: evidence.series,
            goal: cited.goal.map(Into::into),
            cited_value: evidence.cited_value,
            observed_value: evidence.observed_value,
            points_json: evidence.points_json,
        });
    }
    let new = database::queries::suggestions::NewSuggestion {
        title,
        problem,
        impact,
        options,
        recommended: suggestion.recommended,
        signals,
        runs,
        pages,
        comparison_json,
        design: None,
    };
    if grounds.template.is_some_and(|template| !template.proof.is_given(&new)) {
        return reject(database::types::analyses::AnalysisRejection::LacksTemplateEvidence);
    }
    Ok(Verdict::Accepted(new))
}

fn solutions(
    answered: &[sentinel::solution::Solution],
    proven: &std::collections::BTreeSet<&str>,
) -> Option<Vec<sentinel::solution::Solution>> {
    if answered.is_empty() {
        return None;
    }
    let hosts = sentinel::explain::AllowedHosts::new(None, None);
    match sentinel::solution::check(answered, &hosts, |id| proven.contains(id)) {
        Ok(solutions) => Some(solutions),
        Err(refusal) => {
            tracing::warn!(%refusal, "garimpo refused the solutions of an investigation");
            None
        },
    }
}

fn verify_design(
    url: &database::types::loops::ContextUrl,
    earlier: &Suggested,
    designed: &crate::analyses::answer::Designed,
    page: &crate::designs::Page,
    versions: &[database::queries::designs::NewVersion],
) -> Result<
    database::queries::suggestions::NewSuggestion,
    database::types::analyses::AnalysisRejection,
> {
    let options: Option<Vec<_>> =
        designed.variants.iter().map(|variant| choice(&variant.option)).collect();
    let (Some(title), Some(problem), Some(impact), Some(options)) =
        (title(&designed.title), prose(&designed.problem), level(&designed.impact), options)
    else {
        return Err(database::types::analyses::AnalysisRejection::Invalid);
    };
    if designed.recommended >= options.len() {
        return Err(database::types::analyses::AnalysisRejection::Invalid);
    }
    if let Some(reason) = earlier.refusal(&title) {
        return Err(reason);
    }
    Ok(database::queries::suggestions::NewSuggestion {
        title,
        problem,
        impact,
        options,
        recommended: designed.recommended,
        signals: Vec::new(),
        runs: Vec::new(),
        pages: Vec::new(),
        comparison_json: serde_json::json!([]),
        design: Some(database::queries::designs::NewDesign {
            url: url.clone(),
            system_json: page.system.json(),
            screens: page.screens.clone(),
            versions: versions.to_vec(),
        }),
    })
}

pub(crate) async fn verify(
    sources: Sources<'_>,
    analysis: &database::queries::analyses::Analysis,
    token_id: database::types::McpTokenId,
    answer: &crate::analyses::answer::Answer,
) -> Result<Result<Verified, Unavailable>, database::Error> {
    let garimpo = sources.garimpo;
    let unquoted;
    let answer = if let crate::analyses::answer::Answer::Investigated(found) = answer {
        match crate::analyses::quotes::left_out(garimpo, analysis, token_id, found).await? {
            Ok(found) => {
                unquoted = crate::analyses::answer::Answer::Investigated(found);
                &unquoted
            },
            Err(unavailable) => return Ok(Err(unavailable)),
        }
    } else {
        answer
    };
    let (project_id, loop_id) = (analysis.project_id, analysis.loop_id);
    let asker = crate::signals::Asker { token_id, project_id };
    let wanted = cited_ids(answer);
    let wanted_runs = cited_run_ids(answer);
    let (mut known, cited, mut earlier, known_runs, template, now) = garimpo
        .pool
        .read(async move |connection| {
            let known = database::queries::analyses::known(connection, project_id).await?;
            let results =
                database::queries::signal_queries::list_of_token(connection, token_id, &wanted)
                    .await?;
            let reads =
                database::queries::integration_reads::answered_to(connection, token_id, &wanted)
                    .await?;
            let earlier = suggested(connection, project_id, loop_id).await?;
            let runs = database::queries::suggestions::runs_of_project(
                connection,
                project_id,
                &wanted_runs,
            )
            .await?;
            let template = match loop_id {
                None => None,
                Some(loop_id) => crate::loops::templates::of(
                    &database::queries::loops::get_by_id(connection, loop_id).await?,
                ),
            };
            let cited = Cited { results, reads };
            Ok((known, cited, earlier, runs, template, connection.now().get()))
        })
        .await?;
    let mut verified = Verified {
        summary: prose(answer.summary()).unwrap_or_else(|| {
            prose("The analyst gave no summary.").unwrap_or_else(|| unreachable!("a sentence"))
        }),
        proposals: Vec::new(),
        insights: Vec::new(),
        suggestions: Vec::new(),
        revision: None,
        design_system: None,
        fix: None,
        solutions: None,
        rejected: Vec::new(),
    };
    match answer {
        crate::analyses::answer::Answer::Observed(observed) => {
            for probe in &observed.probes {
                let verdict = if known.proposals >= OPEN_PROPOSALS_MAX {
                    Verdict::Rejected(database::types::analyses::AnalysisRejection::TooMany)
                } else {
                    verify_probe(garimpo, project_id, &known, probe, now).await?
                };
                match verdict {
                    Verdict::Accepted(proposal) => {
                        known.proposals += 1;
                        known.probe_names.push(proposal.name.clone());
                        known.probe_queries.push(proposal.spec.query().clone());
                        verified.proposals.push(proposal);
                    },
                    Verdict::Rejected(reason) => {
                        verified.rejected.push(database::queries::analyses::Rejected {
                            item: database::types::analyses::AnalysisItem::Probe,
                            title: title_or_untitled(&probe.name),
                            reason,
                        });
                    },
                    Verdict::Unavailable => return Ok(Err(Unavailable)),
                }
            }
        },
        crate::analyses::answer::Answer::Investigated(investigated) => {
            let mut proven = std::collections::BTreeSet::new();
            for insight in &investigated.insights {
                let verdict = if known.insights >= OPEN_INSIGHTS_MAX {
                    Verdict::Rejected(database::types::analyses::AnalysisRejection::TooMany)
                } else {
                    verify_insight(sources, asker, &known, &cited, insight).await?
                };
                match verdict {
                    Verdict::Accepted(accepted) => {
                        known.insights += 1;
                        known.insight_titles.push(accepted.title.clone());
                        known.insight_fingerprints.push(accepted.fingerprint);
                        verified.insights.push(accepted);
                        proven.extend(insight.cited_results());
                    },
                    Verdict::Rejected(reason) => {
                        verified.rejected.push(database::queries::analyses::Rejected {
                            item: database::types::analyses::AnalysisItem::Insight,
                            title: title_or_untitled(&insight.title),
                            reason,
                        });
                    },
                    Verdict::Unavailable => return Ok(Err(Unavailable)),
                }
            }
            if analysis.finding_fingerprint.is_some() && !verified.insights.is_empty() {
                verified.fix = investigated.fix.as_ref().and_then(|fix| {
                    Some(database::queries::analyses::Fix {
                        title: title(&fix.title)?,
                        brief: prose(&fix.brief)?,
                    })
                });
                verified.solutions = solutions(&investigated.solutions, &proven);
            }
        },
        crate::analyses::answer::Answer::Designed(designed, page, versions) => {
            let url = analysis
                .page_url
                .as_ref()
                .unwrap_or_else(|| unreachable!("only a run with a page answers with designs"));
            verified.design_system =
                brief(&page.system.text()).map(|text| DesignSystem { url: url.clone(), text });
            if !versions.is_empty() {
                match verify_design(url, &earlier, designed, page, versions) {
                    Ok(accepted) => verified.suggestions.push(accepted),
                    Err(reason) => verified.rejected.push(database::queries::analyses::Rejected {
                        item: database::types::analyses::AnalysisItem::Suggestion,
                        title: title_or_untitled(&designed.title),
                        reason,
                    }),
                }
            }
        },
        crate::analyses::answer::Answer::Revised(_, version) => {
            verified.revision = Some(version.clone());
        },
        crate::analyses::answer::Answer::Suggested(suggested, visited) => {
            let grounds = Grounds {
                project_id,
                results: &cited.results,
                runs: &known_runs,
                tour: &analysis.tour,
                visited,
                template,
            };
            for suggestion in &suggested.suggestions {
                let verdict = verify_suggestion(garimpo, &earlier, &grounds, suggestion).await?;
                match verdict {
                    Verdict::Accepted(accepted) => {
                        earlier.add(&accepted.title);
                        verified.suggestions.push(accepted);
                    },
                    Verdict::Rejected(reason) => {
                        verified.rejected.push(database::queries::analyses::Rejected {
                            item: database::types::analyses::AnalysisItem::Suggestion,
                            title: title_or_untitled(&suggestion.title),
                            reason,
                        });
                    },
                    Verdict::Unavailable => return Ok(Err(Unavailable)),
                }
            }
        },
    }
    Ok(Ok(verified))
}

pub(crate) async fn store(
    connection: &mut database::WriteConnection<'_>,
    analysis: &database::queries::analyses::Analysis,
    verified: &Verified,
) -> Result<(), database::Error> {
    let known = database::queries::analyses::known(connection, analysis.project_id).await?;
    let mut rejected = verified.rejected.clone();
    let duplicate = database::types::analyses::AnalysisRejection::Duplicate;
    for proposal in &verified.proposals {
        if known.probe_names.contains(&proposal.name)
            || known.probe_queries.contains(proposal.spec.query())
        {
            rejected.push(database::queries::analyses::Rejected {
                item: database::types::analyses::AnalysisItem::Probe,
                title: title_or_untitled(proposal.name.as_str()),
                reason: duplicate,
            });
            continue;
        }
        database::queries::analyses::insert_proposal(connection, analysis, proposal).await?;
    }
    for insight in &verified.insights {
        let words = same_words(insight.title.as_str());
        if known.insight_fingerprints.contains(&insight.fingerprint)
            || known.insight_titles.iter().any(|open| same_words(open.as_str()) == words)
        {
            rejected.push(database::queries::analyses::Rejected {
                item: database::types::analyses::AnalysisItem::Insight,
                title: insight.title.clone(),
                reason: duplicate,
            });
            continue;
        }
        database::queries::analyses::insert_insight(connection, analysis, insight).await?;
    }
    let mut earlier = suggested(connection, analysis.project_id, analysis.loop_id).await?;
    for suggestion in &verified.suggestions {
        if let Some(reason) = earlier.refusal(&suggestion.title) {
            rejected.push(database::queries::analyses::Rejected {
                item: database::types::analyses::AnalysisItem::Suggestion,
                title: suggestion.title.clone(),
                reason,
            });
            continue;
        }
        database::queries::suggestions::insert(connection, analysis, suggestion).await?;
        earlier.add(&suggestion.title);
    }
    if let Some(version) = &verified.revision {
        let inserted =
            database::queries::designs::insert_revision(connection, analysis, version).await?;
        if inserted == database::queries::designs::InsertRevisionOutcome::TooMany {
            rejected.push(database::queries::analyses::Rejected {
                item: database::types::analyses::AnalysisItem::Suggestion,
                title: title_or_untitled(&verified.summary),
                reason: database::types::analyses::AnalysisRejection::TooMany,
            });
        }
    }
    if let Some(DesignSystem { url, text }) = &verified.design_system {
        let project_id = analysis.project_id;
        database::queries::loops::refresh_design_system(
            connection,
            project_id,
            &design_system_title(url),
            url,
            text,
        )
        .await?;
    }
    database::queries::analyses::insert_rejections(connection, analysis, &rejected).await?;
    let solutions_json = verified.solutions.as_ref().map(|solutions| {
        serde_json::to_value(solutions)
            .unwrap_or_else(|error| unreachable!("a solution always serializes: {error}"))
    });
    database::queries::analyses::complete(
        connection,
        analysis,
        &verified.summary,
        verified.fix.as_ref().filter(|_| solutions_json.is_none()),
        solutions_json.as_ref(),
    )
    .await?;
    if let Some(fingerprint) = &analysis.finding_fingerprint {
        crate::sentinel::investigation::attach(connection, fingerprint).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_value_reproduces_within_five_percent() {
        for (cited, observed) in [(100.0, 100.0), (100.0, 95.5), (0.0, 0.0), (-2.0, -2.05)] {
            assert!(super::reproduces(cited, observed), "{cited} {observed}");
        }
        for (cited, observed) in
            [(100.0, 94.0), (1.0, 0.0), (0.0, 1.0), (2.0, -2.0), (f64::NAN, 1.0)]
        {
            assert!(!super::reproduces(cited, observed), "{cited} {observed}");
        }
    }

    #[test]
    fn titles_are_compared_by_their_words() {
        assert_eq!(
            super::same_words("Pods restart  often!"),
            super::same_words("pods-restart often")
        );
        assert_ne!(super::same_words("Pods restart"), super::same_words("Pods crash"));
    }

    #[test]
    fn what_an_agent_writes_is_redacted_and_bounded() {
        let token = "ghp_0123456789abcdefghijABCDEFGHIJ012345";
        let said = super::prose(&format!("found {token}\nin\u{1b}[0m logs")).unwrap();
        assert!(!said.contains(token), "{said:?}");
        assert!(said.contains("\nin "), "{said:?}");
        assert!(super::prose("  ").is_none());
        assert_eq!(super::title(&"é".repeat(300)).unwrap().as_str().len(), 200);
    }
}
