#[derive(Debug, Clone, PartialEq)]
pub struct Investigation {
    pub analysis: database::types::Uuidv7,
    pub finished_at: time::OffsetDateTime,
    pub text: sentinel::render::Investigation,
    pub solutions: Vec<sentinel::solution::Solution>,
    pub claims: Vec<sentinel::solution::Claim>,
    pub sources: Vec<Cited>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cited {
    pub source: sentinel::solution::Source,
    pub is_from_database: bool,
}

const CAUSES_CLAIMED: usize = sentinel::solution::CLAIMS_MAX - 1;
const CLAIM_CHARS_MAX: usize = database::types::insights::INSIGHT_TITLE_BYTES_MAX
    + database::types::analyses::ANALYST_PROSE_BYTES_MAX
    + 2;

pub(crate) fn claim(text: &str, sources: Vec<String>) -> Option<sentinel::solution::Claim> {
    let hosts = sentinel::explain::AllowedHosts::new(None, None);
    let text = sentinel::explain::sanitize_text(text, &hosts, CLAIM_CHARS_MAX);
    (!text.is_empty()).then_some(sentinel::solution::Claim { text, sources })
}

fn claims(
    summary: &str,
    insights: &[database::queries::analyses::CitedInsight],
) -> Vec<sentinel::solution::Claim> {
    let summary = claim(summary, Vec::new());
    let causes = insights.iter().take(CAUSES_CLAIMED).map(|cited| {
        let from_databases = cited.database_evidence.iter().map(|evidence| evidence.result_id);
        let sources: std::collections::BTreeSet<String> = cited
            .evidence
            .iter()
            .map(|evidence| evidence.result_id)
            .chain(from_databases)
            .map(|id| id.to_string())
            .collect();
        let (title, summary) = (cited.insight.title.as_str(), cited.insight.summary.as_str());
        claim(&format!("{title}. {summary}"), sources.into_iter().collect())
    });
    std::iter::once(summary).chain(causes).flatten().collect()
}

fn sources(insights: &[database::queries::analyses::CitedInsight]) -> Vec<Cited> {
    let mut found: Vec<Cited> = Vec::new();
    let mut add = |id: String, label: &str, text: String, detail: String, is_from_database| {
        if let Some(known) = found.iter_mut().find(|cited| cited.source.id == id) {
            known.source.text.push(' ');
            known.source.text.push_str(&text);
            if let Some(known) = &mut known.source.detail {
                known.push('\n');
                known.push_str(&detail);
            }
            return;
        }
        let source = sentinel::solution::Source {
            id,
            label: label.to_owned(),
            text,
            detail: Some(detail),
            url: None,
        };
        found.push(Cited { source, is_from_database });
    };
    for cited in insights {
        for evidence in &cited.evidence {
            let label = match evidence.kind {
                database::types::observability::ProjectProbeKind::Metrics => "Metric",
                database::types::observability::ProjectProbeKind::Logs => "Logs",
                database::types::observability::ProjectProbeKind::Traces => "Traces",
            };
            let id = evidence.result_id.to_string();
            add(id, label, measured_plainly(evidence), measured(evidence), false);
        }
        for evidence in &cited.database_evidence {
            let id = evidence.result_id.to_string();
            add(id, "Database", counted_plainly(evidence), counted(evidence), true);
        }
    }
    found
}

pub(crate) fn stored_solutions(
    json: Option<serde_json::Value>,
) -> Vec<sentinel::solution::Solution> {
    let Some(json) = json else {
        return Vec::new();
    };
    let stored = serde_json::from_value(json).unwrap_or_else(|error| {
        tracing::error!(%error, "the stored solutions of an investigation are invalid");
        Vec::new()
    });
    sentinel::solution::telling(stored)
}

fn from_analysis(
    analysis: database::queries::analyses::Analysis,
    insights: Vec<database::queries::analyses::CitedInsight>,
) -> Investigation {
    let (Some(summary), Some(finished_at)) = (analysis.summary, analysis.finished_at) else {
        unreachable!("a completed analysis has a summary and an end")
    };
    let solutions = stored_solutions(analysis.solutions_json);
    let claims = claims(summary.as_str(), &insights);
    let sources = sources(&insights);
    let causes = insights
        .into_iter()
        .map(|cited| sentinel::render::Cause {
            title: cited.insight.title.as_str().to_owned(),
            summary: cited.insight.summary.as_str().to_owned(),
            action: cited.insight.action.as_str().to_owned(),
            evidence: cited.evidence.iter().map(measured).collect(),
            database_evidence: cited.database_evidence.iter().map(counted).collect(),
        })
        .collect();
    let recommended = solutions.first().map(|solution| sentinel::render::Fix {
        title: solution.title.clone(),
        brief: solution.plan.what_to_change.clone(),
    });
    let fix = recommended.or_else(|| {
        let (title, brief) = analysis.fix_title.zip(analysis.fix_brief)?;
        let (title, brief) = (title.as_str().to_owned(), brief.as_str().to_owned());
        (!sentinel::solution::vague::says_nothing(&title))
            .then_some(sentinel::render::Fix { title, brief })
    });
    let text =
        sentinel::render::Investigation { summary: summary.as_str().to_owned(), causes, fix };
    Investigation { analysis: analysis.public_id, finished_at, text, solutions, claims, sources }
}

pub(crate) async fn load(
    connection: &mut database::ReadConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
) -> Result<Option<Investigation>, database::Error> {
    let found = database::queries::analyses::latest_explanation_of(connection, fingerprint).await?;
    let Some(analysis) = found else {
        return Ok(None);
    };
    let results = database::queries::analyses::results_of(connection, &[analysis.id]).await?;
    Ok(Some(from_analysis(analysis, results.insights)))
}

pub(super) async fn load_many(
    connection: &mut database::ReadConnection<'_>,
    fingerprints: &[database::types::sentinel::SentinelFingerprint],
) -> Result<
    std::collections::BTreeMap<database::types::sentinel::SentinelFingerprint, Investigation>,
    database::Error,
> {
    if fingerprints.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let analyses =
        database::queries::analyses::latest_explanations_of(connection, fingerprints).await?;
    if analyses.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let mut insights_by_analysis: std::collections::BTreeMap<
        database::types::AnalysisId,
        Vec<database::queries::analyses::CitedInsight>,
    > = std::collections::BTreeMap::new();
    let chunk_size = usize::from(database::queries::analyses::LISTED_MAX);
    let ids: Vec<_> = analyses.iter().map(|analysis| analysis.id).collect();
    for chunk in ids.chunks(chunk_size) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= chunk_size);
        let results = database::queries::analyses::results_of(connection, chunk).await?;
        for cited in results.insights {
            insights_by_analysis.entry(cited.insight.analysis_id).or_default().push(cited);
        }
    }
    let mut loaded = std::collections::BTreeMap::new();
    for analysis in analyses {
        let fingerprint = analysis
            .finding_fingerprint
            .clone()
            .unwrap_or_else(|| unreachable!("explanation analyses carry their fingerprint"));
        let insights = insights_by_analysis.remove(&analysis.id).unwrap_or_default();
        let previous = loaded.insert(fingerprint, from_analysis(analysis, insights));
        assert!(previous.is_none(), "one latest explanation per finding fingerprint");
    }
    assert_eq!(insights_by_analysis.len(), 0);
    assert!(loaded.len() <= fingerprints.len());
    Ok(loaded)
}

fn measured(evidence: &database::queries::analyses::Evidence) -> String {
    let series = evidence
        .series
        .as_ref()
        .filter(|series| series.as_str() != "{}")
        .map_or_else(String::new, |series| format!(" of {}", series.as_str()));
    let query = match evidence.kind {
        database::types::observability::ProjectProbeKind::Logs => "a log query that is in garimpo",
        database::types::observability::ProjectProbeKind::Metrics
        | database::types::observability::ProjectProbeKind::Traces => evidence.query.as_str(),
    };
    format!(
        "{}{series} is {} between {} and {} in {query}",
        evidence.measure.label(),
        sentinel::config::format_value(evidence.observed_value),
        sentinel::render::when(evidence.window_start),
        sentinel::render::when(evidence.window_end),
    )
}

fn measured_plainly(evidence: &database::queries::analyses::Evidence) -> String {
    format!(
        "The {} was {} between {} and {}.",
        evidence.measure.label(),
        sentinel::problem::words::number(evidence.observed_value),
        sentinel::render::when(evidence.window_start),
        sentinel::render::when(evidence.window_end),
    )
}

fn counted_plainly(evidence: &database::queries::analyses::DatabaseEvidence) -> String {
    let what = evidence.column_name.as_ref().map_or_else(
        || "number of rows".to_owned(),
        |column| sentinel::problem::words::spoken(column.as_str()),
    );
    format!(
        "The {what} was {} on {}.",
        sentinel::problem::words::number(evidence.observed_value),
        sentinel::render::when(evidence.asked_at),
    )
}

fn counted(evidence: &database::queries::analyses::DatabaseEvidence) -> String {
    format!(
        "{} is {}, first read {}, in {}",
        evidence.column_name.as_ref().map_or("number of rows", |column| column.as_str()),
        sentinel::config::format_value(evidence.observed_value),
        sentinel::render::when(evidence.asked_at),
        evidence.query.as_str(),
    )
}

pub(super) const fn needs_enrichment(write: &crate::sentinel::suggestions::SentinelWrite) -> bool {
    matches!(
        write.write,
        crate::sentinel::SentinelWritePayload::Open { .. }
            | crate::sentinel::SentinelWritePayload::Reopen { .. }
    )
}

pub(super) fn enrich_with(
    write: &crate::sentinel::suggestions::SentinelWrite,
    investigation: Option<&Investigation>,
) -> crate::sentinel::suggestions::SentinelWrite {
    if investigation.is_some() {
        assert!(needs_enrichment(write));
    }
    let mut enriched = write.clone();
    let body = match &mut enriched.write {
        crate::sentinel::SentinelWritePayload::Open { body, .. }
        | crate::sentinel::SentinelWritePayload::Reopen { body, .. } => body,
        crate::sentinel::SentinelWritePayload::Comment { .. }
        | crate::sentinel::SentinelWritePayload::Quiet { .. } => return enriched,
    };
    if let Some(investigation) = investigation {
        *body = sentinel::render::with_investigation(body, &investigation.text, write.audience);
    }
    enriched
}

pub(super) async fn enrich(
    connection: &mut database::ReadConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    write: &crate::sentinel::suggestions::SentinelWrite,
) -> Result<crate::sentinel::suggestions::SentinelWrite, database::Error> {
    if !needs_enrichment(write) {
        return Ok(write.clone());
    }
    let investigation = load(connection, fingerprint).await?;
    Ok(enrich_with(write, investigation.as_ref()))
}

pub(crate) async fn attach(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
) -> Result<(), database::Error> {
    database::queries::sentinel::get_finding_for_update(connection, fingerprint).await?;
    let waiting = crate::sentinel::suggestions::waiting_for(connection, fingerprint).await?;
    let Some(crate::sentinel::suggestions::Suggestion { action, write }) =
        waiting.and_then(crate::sentinel::suggestions::Suggestion::from_action)
    else {
        return Ok(());
    };
    let enriched = enrich(connection, fingerprint, &write).await?;
    if enriched != write {
        let issue = match (action.issue_repo, action.issue_number, action.issue_url) {
            (Some(repo), Some(number), Some(url)) => {
                Some(database::queries::sentinel::IssueRef { repo, number, url })
            },
            _ => None,
        };
        database::queries::sentinel::refresh_suggestion(
            connection,
            action.id,
            &enriched.to_json(),
            issue.as_ref(),
        )
        .await?;
    }
    Ok(())
}
