const NO_GITHUB: &str = "garimpo needs its GitHub App to file issues.";
const BEING_STARTED: &str = "Someone is starting it now. Reload in a moment.";
const ANSWERED: &str = "It was already started or dismissed.";
const INTERRUPTED: &str = "An earlier start didn't finish, so GitHub may already have the issue. \
                           Look for it before you start again.";

const fn level(level: database::types::loops::SuggestionLevel) -> sentinel::solution::Level {
    match level {
        database::types::loops::SuggestionLevel::Low => sentinel::solution::Level::Low,
        database::types::loops::SuggestionLevel::Medium => sentinel::solution::Level::Medium,
        database::types::loops::SuggestionLevel::High => sentinel::solution::Level::High,
    }
}

fn rating(
    found: Option<database::types::loops::SuggestionLevel>,
    note: &database::types::analyses::AnalystProse,
) -> crate::inbox::detail::Rating {
    crate::inbox::detail::Rating { level: found.map(level), note: Some(note.as_str().to_owned()) }
}

fn position(raw: database::types::NonNegativeSmallint) -> usize {
    usize::try_from(*raw).unwrap_or_else(|_| unreachable!("a position isn't negative"))
}

fn sources(detail: &database::queries::suggestions::Detail) -> Vec<crate::inbox::detail::Source> {
    let mut sources = Vec::new();
    for run in &detail.runs {
        sources.push(crate::inbox::detail::Source {
            id: format!("run-{}", *run.run_id),
            label: format!("Run {}", *run.run_id),
            text: run.note.as_str().to_owned(),
            detail: None,
            url: Some(format!("/runs/{}", *run.run_id)),
            at: Some(run.created_at),
        });
    }
    for (index, signal) in detail.signals.iter().enumerate() {
        sources.push(crate::inbox::detail::Source {
            id: format!("signal-{}", index + 1),
            label: match signal.kind {
                database::types::observability::ProjectProbeKind::Metrics => "Metric",
                database::types::observability::ProjectProbeKind::Logs => "Logs",
                database::types::observability::ProjectProbeKind::Traces => "Traces",
            }
            .to_owned(),
            text: signal.note.as_str().to_owned(),
            detail: None,
            url: None,
            at: Some(signal.window_end),
        });
    }
    for (index, page) in detail.pages.iter().enumerate() {
        sources.push(crate::inbox::detail::Source {
            id: format!("page-{}", index + 1),
            label: "Page".to_owned(),
            text: page.note.as_str().to_owned(),
            detail: None,
            url: Some(page.url.as_str().to_owned()),
            at: Some(page.captured_at),
        });
    }
    if let Some(design) = &detail.design {
        sources.push(crate::inbox::detail::Source {
            id: "design".to_owned(),
            label: "Page".to_owned(),
            text: "The page as it was when the loop looked at it.".to_owned(),
            detail: None,
            url: Some(design.page.url.as_str().to_owned()),
            at: Some(design.page.captured_at),
        });
    }
    sources
}

const fn moved(state: database::types::loops::SuggestionState) -> &'static str {
    match state {
        database::types::loops::SuggestionState::New => "A loop suggested it",
        database::types::loops::SuggestionState::Started => "Its issue is on GitHub",
        database::types::loops::SuggestionState::InProgress => "A draft pull request was opened",
        database::types::loops::SuggestionState::ReadyForReview => {
            "A pull request is ready for review"
        },
        database::types::loops::SuggestionState::Merged => "The pull request was merged",
        database::types::loops::SuggestionState::Closed => "The issue was closed",
        database::types::loops::SuggestionState::Reflected => "Someone said how it went",
        database::types::loops::SuggestionState::Dismissed => "Dismissed",
    }
}

fn events(detail: &database::queries::suggestions::Detail) -> Vec<crate::inbox::detail::Event> {
    let suggestion = &detail.listed.suggestion;
    let (owner, repo) = (detail.listed.github_owner.as_str(), detail.listed.github_repo.as_str());
    let pull = suggestion
        .pull_request_number
        .map(|number| format!("https://github.com/{owner}/{repo}/pull/{}", *number));
    let issue = suggestion.issue_url.as_ref().map(|url| url.as_str().to_owned());
    detail
        .events
        .iter()
        .map(|event| {
            let mut shown = crate::inbox::detail::Event::new(event.at, moved(event.state));
            match event.state {
                database::types::loops::SuggestionState::New
                | database::types::loops::SuggestionState::Reflected => {
                    if event.state == database::types::loops::SuggestionState::Reflected {
                        shown.text =
                            suggestion.outcome_note.as_ref().map(|note| note.as_str().to_owned());
                    }
                },
                database::types::loops::SuggestionState::Dismissed => {
                    shown.text =
                        suggestion.dismiss_reason.as_ref().map(|why| why.as_str().to_owned());
                },
                database::types::loops::SuggestionState::Started
                | database::types::loops::SuggestionState::Closed => shown.url.clone_from(&issue),
                database::types::loops::SuggestionState::InProgress
                | database::types::loops::SuggestionState::ReadyForReview
                | database::types::loops::SuggestionState::Merged => shown.url.clone_from(&pull),
            }
            shown
        })
        .collect()
}

fn start(
    detail: &database::queries::suggestions::Detail,
    around: crate::inbox::detail::Around<'_>,
    now: time::OffsetDateTime,
) -> crate::inbox::detail::Start {
    let suggestion = &detail.listed.suggestion;
    if suggestion.state != database::types::loops::SuggestionState::New {
        return crate::inbox::detail::Start::Blocked(ANSWERED);
    }
    if suggestion.handoff_until.is_some_and(|until| until > now) {
        return crate::inbox::detail::Start::Blocked(BEING_STARTED);
    }
    if !around.can_file {
        return crate::inbox::detail::Start::Blocked(NO_GITHUB);
    }
    let base_url = around.base_url.map(|base| base.trim_end_matches('/'));
    crate::inbox::detail::Start::Ready(Box::new(crate::inbox::detail::Ready {
        verb: crate::sentinel::filing::Verb::Open,
        repository: format!(
            "{}/{}",
            detail.listed.github_owner.as_str(),
            detail.listed.github_repo.as_str()
        ),
        issue_number: None,
        labels: vec![crate::loops::brief::LABEL.to_owned()],
        ending: crate::loops::brief::footer(suggestion.public_id, base_url),
        digest: None,
        fixed_text: None,
        warning: suggestion.handoff_until.map(|_| INTERRUPTED),
    }))
}

fn draft(
    detail: &database::queries::suggestions::Detail,
    option: usize,
    base_url: Option<&str>,
) -> crate::loops::brief::Draft {
    let chosen = detail.listed.suggestion.chosen_version_id;
    let shown = detail.design.as_ref().and_then(|design| {
        let of_option =
            || design.versions.iter().filter(|version| position(version.position) == option);
        let version = of_option()
            .find(|version| Some(version.id) == chosen)
            .or_else(|| of_option().rfind(|version| version.accessible))?;
        Some((design, version))
    });
    match shown {
        Some((design, version)) => {
            crate::loops::brief::draft_design(detail, design, version, base_url)
        },
        None => crate::loops::brief::draft(detail, option, base_url),
    }
}

pub(super) async fn read(
    connection: &mut database::ReadConnection<'_>,
    public_id: database::types::Uuidv7,
    around: crate::inbox::detail::Around<'_>,
) -> Result<Option<crate::inbox::detail::Found>, database::Error> {
    let now = connection.now().get();
    let Some(detail) = database::queries::suggestions::get(connection, public_id).await? else {
        return Ok(None);
    };
    let suggestion = &detail.listed.suggestion;
    let sources = sources(&detail);
    let recommended = position(suggestion.recommended_position);
    let base_url = around.base_url.map(|base| base.trim_end_matches('/'));
    let mut offers: Vec<_> = detail
        .options
        .iter()
        .enumerate()
        .map(|(option, found)| crate::inbox::detail::Offer {
            option,
            title: found.title.as_str().to_owned(),
            summary: found.summary.as_str().to_owned(),
            impact: rating(found.impact_level.or(Some(suggestion.impact)), &found.impact),
            scope: rating(found.scope_level, &found.scope),
            risk: rating(Some(found.risk_level), &found.risk),
            is_runbook: false,
            draft: draft(&detail, option, base_url),
            checks: Vec::new(),
        })
        .collect();
    offers.sort_by_key(|offer| (offer.option != recommended, offer.option));
    let matters = offers
        .first()
        .and_then(|offer| offer.impact.note.clone())
        .unwrap_or_else(|| suggestion.problem.as_str().to_owned());
    let claim = sentinel::solution::Claim {
        text: suggestion.problem.as_str().to_owned(),
        sources: sources.iter().map(|source| source.id.clone()).collect(),
    };
    let count = sources.len();
    let from = if count == 1 { "one source".to_owned() } else { format!("{count} sources") };
    Ok(Some(crate::inbox::detail::Found {
        wrong: suggestion.problem.as_str().to_owned(),
        matters: Some(matters),
        no_recommendation: None,
        claims: vec![claim],
        sources,
        offers,
        recommended,
        chosen: suggestion.chosen_position.map(position),
        origin: crate::inbox::detail::Origin::Loop,
        start: start(&detail, around, now),
        chart: None,
        activity: format!(
            "The loop {} suggested it from {from}.",
            detail.listed.loop_name.as_str()
        ),
        events: events(&detail),
        issue: None,
        can_unmute: false,
    }))
}
