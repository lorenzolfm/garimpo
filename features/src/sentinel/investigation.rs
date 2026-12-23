#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Investigation {
    pub analysis: database::types::Uuidv7,
    pub finished_at: time::OffsetDateTime,
    pub text: sentinel::render::Investigation,
}

pub(super) async fn load(
    connection: &mut database::ReadConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
) -> Result<Option<Investigation>, database::Error> {
    let found = database::queries::analyses::latest_explanation_of(connection, fingerprint).await?;
    let Some(analysis) = found else {
        return Ok(None);
    };
    let results = database::queries::analyses::results_of(connection, &[analysis.id]).await?;
    let (Some(summary), Some(finished_at)) = (analysis.summary, analysis.finished_at) else {
        unreachable!("a completed analysis has a summary and an end")
    };
    let causes = results
        .insights
        .into_iter()
        .map(|cited| sentinel::render::Cause {
            title: cited.insight.title.as_str().to_owned(),
            summary: cited.insight.summary.as_str().to_owned(),
            action: cited.insight.action.as_str().to_owned(),
            evidence: cited
                .evidence
                .iter()
                .map(measured)
                .chain(cited.database_evidence.iter().map(counted))
                .collect(),
        })
        .collect();
    let fix = analysis.fix_title.zip(analysis.fix_brief).map(|(title, brief)| {
        sentinel::render::Fix { title: title.as_str().to_owned(), brief: brief.as_str().to_owned() }
    });
    let text =
        sentinel::render::Investigation { summary: summary.as_str().to_owned(), causes, fix };
    Ok(Some(Investigation { analysis: analysis.public_id, finished_at, text }))
}

fn measured(evidence: &database::queries::analyses::Evidence) -> String {
    let series = evidence
        .series
        .as_ref()
        .filter(|series| series.as_str() != "{}")
        .map_or_else(String::new, |series| format!(" of {}", series.as_str()));
    format!(
        "{}{series} is {} between {} and {} in {}",
        evidence.measure.label(),
        sentinel::config::format_value(evidence.observed_value),
        sentinel::render::when(evidence.window_start),
        sentinel::render::when(evidence.window_end),
        evidence.query.as_str(),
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

pub(super) async fn enrich(
    connection: &mut database::ReadConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    write: &crate::sentinel::suggestions::SentinelWrite,
) -> Result<crate::sentinel::suggestions::SentinelWrite, database::Error> {
    let mut enriched = write.clone();
    let body = match &mut enriched.write {
        crate::sentinel::SentinelWritePayload::Open { body, .. }
        | crate::sentinel::SentinelWritePayload::Reopen { body, .. } => body,
        crate::sentinel::SentinelWritePayload::Comment { .. }
        | crate::sentinel::SentinelWritePayload::Quiet { .. } => return Ok(enriched),
    };
    if let Some(investigation) = load(connection, fingerprint).await? {
        *body = sentinel::render::with_investigation(body, &investigation.text, write.audience);
    }
    Ok(enriched)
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
