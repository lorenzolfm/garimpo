const CAME_BACK_AFTER: time::Duration = time::Duration::hours(3);

const NOT_SET_UP: &str = "Sentinel isn't set up here, so garimpo can't file this for you.";
const ARCHIVED: &str = "It is archived, or its issue was closed as not planned.";
const TRACKED: &str = "An open issue already tracks it.";
const UNREADABLE: &str = "garimpo can't read the suggestion that waits for this finding.";

struct Explained {
    claims: Vec<sentinel::solution::Claim>,
    sources: Vec<crate::inbox::detail::Source>,
    offers: Vec<crate::inbox::detail::Offer>,
    origin: crate::inbox::detail::Origin,
}

struct Known {
    investigation: Option<crate::sentinel::investigation::Investigation>,
    explanation: Option<(sentinel::explain::Explanation, time::OffsetDateTime)>,
}

fn offers(
    solutions: &[sentinel::solution::Solution],
    title: &str,
    prompt: impl Fn(&sentinel::solution::Solution) -> String,
) -> Vec<crate::inbox::detail::Offer> {
    solutions
        .iter()
        .enumerate()
        .map(|(option, solution)| crate::inbox::detail::Offer {
            option,
            title: solution.title.clone(),
            summary: solution.summary.clone(),
            impact: crate::inbox::detail::Rating::of(solution.impact),
            scope: crate::inbox::detail::Rating::of(solution.scope),
            risk: crate::inbox::detail::Rating::of(solution.risk),
            draft: crate::loops::brief::Draft { title: title.to_owned(), body: prompt(solution) },
            checks: crate::fixes::plan::valid_proposals(&solution.checks),
        })
        .collect()
}

fn investigated(
    investigation: &crate::sentinel::investigation::Investigation,
    row: &database::queries::sentinel::SentinelFinding,
    finding: &sentinel::finding::Finding,
    context: sentinel::render::Context<'_>,
) -> Explained {
    let audience = context.audience;
    let measured = sentinel::solution::sources(finding, context);
    let title = sentinel::render::public_title(finding, audience);
    let is_private = audience == sentinel::render::Audience::Private;
    let offers = offers(&investigation.solutions, &title, |solution| {
        let cited = investigation
            .sources
            .iter()
            .filter(|cited| solution.evidence.contains(&cited.source.id))
            .filter(|cited| is_private || !cited.is_from_database)
            .map(|cited| &cited.source);
        let evidence: Vec<_> = measured.iter().chain(cited).collect();
        sentinel::solution::prompt(audience, &investigation.claims, &evidence, &solution.plan)
    });
    let mut sources: Vec<_> = measured
        .into_iter()
        .map(|source| crate::inbox::detail::Source::at(source, row.last_seen))
        .collect();
    sources.extend(investigation.sources.iter().map(|cited| {
        crate::inbox::detail::Source::at(cited.source.clone(), investigation.finished_at)
    }));
    let claims = investigation.claims.clone();
    Explained { claims, sources, offers, origin: crate::inbox::detail::Origin::Investigation }
}

fn explained(
    explanation: &sentinel::explain::Explanation,
    at: time::OffsetDateTime,
    finding: &sentinel::finding::Finding,
    context: sentinel::render::Context<'_>,
) -> Explained {
    let audience = context.audience;
    let title = sentinel::render::public_title(finding, audience);
    let offers = offers(explanation.solutions(), &title, |solution| {
        let is_claimed =
            |id: &String| explanation.claims().iter().any(|claim| claim.sources.contains(id));
        let evidence: Vec<_> = explanation
            .sources()
            .iter()
            .filter(|source| solution.evidence.contains(&source.id) || is_claimed(&source.id))
            .collect();
        sentinel::solution::prompt(audience, explanation.claims(), &evidence, &solution.plan)
    });
    Explained {
        claims: explanation.claims().to_vec(),
        sources: explanation
            .sources()
            .iter()
            .map(|source| crate::inbox::detail::Source::at(source.clone(), at))
            .collect(),
        offers,
        origin: crate::inbox::detail::Origin::Model,
    }
}

fn plain(
    investigation: Option<&crate::sentinel::investigation::Investigation>,
    row: &database::queries::sentinel::SentinelFinding,
    finding: &sentinel::finding::Finding,
    context: sentinel::render::Context<'_>,
) -> Explained {
    let audience = context.audience;
    let is_private = audience == sentinel::render::Audience::Private;
    let found = investigation.filter(|_| audience.explained());
    let sources: Vec<_> = found
        .into_iter()
        .flat_map(|found| &found.sources)
        .filter(|cited| is_private || !cited.is_from_database)
        .map(|cited| cited.source.clone())
        .collect();
    let mut claims = found.map_or_else(Vec::new, |found| found.claims.clone());
    for claim in &mut claims {
        claim.sources.retain(|id| sources.iter().any(|source| source.id == *id));
    }
    if let Some(fix) = found.and_then(|found| found.text.fix.as_ref()) {
        let idea = format!("The analyst's idea for a small fix: {}. {}", fix.title, fix.brief);
        claims.extend(crate::sentinel::investigation::claim(&idea, Vec::new()));
    }
    let investigated = sentinel::solution::Investigated { claims: &claims, sources: &sources };
    let plain = sentinel::solution::plain(finding, context, investigated);
    let sources = plain
        .sources
        .into_iter()
        .map(|source| {
            let is_cited = sources.iter().any(|cited| cited.id == source.id);
            let at = found.filter(|_| is_cited).map_or(row.last_seen, |found| found.finished_at);
            crate::inbox::detail::Source::at(source, at)
        })
        .collect();
    let is_known = plain.offers.iter().any(|offer| offer.ratings.is_some());
    let title = sentinel::render::public_title(finding, audience);
    let offers = plain
        .offers
        .into_iter()
        .enumerate()
        .map(|(option, offer)| {
            let rating = |of: fn(sentinel::solution::Ratings) -> sentinel::solution::Level| {
                offer.ratings.map_or(crate::inbox::detail::Rating::UNRATED, |ratings| {
                    crate::inbox::detail::Rating::of(of(ratings))
                })
            };
            crate::inbox::detail::Offer {
                option,
                impact: rating(|ratings| ratings.impact),
                scope: rating(|ratings| ratings.scope),
                risk: rating(|ratings| ratings.risk),
                title: offer.title,
                summary: offer.summary,
                draft: crate::loops::brief::Draft { title: title.clone(), body: offer.prompt },
                checks: Vec::new(),
            }
        })
        .collect();
    let origin = if is_known {
        crate::inbox::detail::Origin::Rules
    } else {
        crate::inbox::detail::Origin::Runbook
    };
    Explained { claims: plain.claims, sources, offers, origin }
}

fn explain(
    known: &Known,
    row: &database::queries::sentinel::SentinelFinding,
    finding: &sentinel::finding::Finding,
    context: sentinel::render::Context<'_>,
) -> Explained {
    let investigation = known.investigation.as_ref();
    let solved = investigation.filter(|found| !found.solutions.is_empty());
    let explanation =
        known.explanation.as_ref().filter(|(explanation, _)| !explanation.solutions().is_empty());
    let best = crate::inbox::fixes::Best::of(
        context.audience,
        row.active_since,
        solved.map(|found| found.finished_at),
        explanation.is_some(),
    );
    match (best, solved, explanation) {
        (crate::inbox::fixes::Best::Investigation, Some(found), _) => {
            investigated(found, row, finding, context)
        },
        (crate::inbox::fixes::Best::Explanation, _, Some((explanation, at))) => {
            explained(explanation, *at, finding, context)
        },
        _ => plain(investigation, row, finding, context),
    }
}

fn chart(
    finding: &sentinel::finding::Finding,
    sightings: &[database::queries::sentinel::SentinelSighting],
) -> Option<crate::inbox::detail::Chart> {
    let mut points: Vec<_> = sightings
        .iter()
        .filter_map(|sighting| {
            let evidence: sentinel::finding::Evidence =
                <_ as serde::Deserialize>::deserialize(&sighting.evidence_json).ok()?;
            Some((sighting.seen_at, evidence.observed(sighting.seen_at)?))
        })
        .collect();
    points.sort_by_key(|(at, _)| *at);
    if points.is_empty() {
        return None;
    }
    let threshold = |value: f64| crate::inbox::detail::Line {
        label: format!("limit: {}", sentinel::problem::words::number(value)),
        value,
    };
    let (label, line) = match finding.evidence() {
        sentinel::finding::Evidence::Metric(metric) => {
            ("Value in each check", Some(threshold(metric.threshold())))
        },
        sentinel::finding::Evidence::Traces(traces) => {
            ("Value in each check", Some(threshold(traces.threshold())))
        },
        sentinel::finding::Evidence::Logs(logs) => {
            let label = format!("{} hours earlier", logs.baseline_offset_hours());
            (
                "Error lines in each check",
                Some(crate::inbox::detail::Line { label, value: logs.baseline() }),
            )
        },
        sentinel::finding::Evidence::Alert(_) => ("Minutes that the alert has fired", None),
        sentinel::finding::Evidence::Test { .. } | sentinel::finding::Evidence::Digest(_) => {
            return None;
        },
    };
    Some(crate::inbox::detail::Chart { label, points, line })
}

fn seen(
    row: &database::queries::sentinel::SentinelFinding,
    sightings: &[database::queries::sentinel::SentinelSighting],
) -> Vec<crate::inbox::detail::Event> {
    let mut events = vec![crate::inbox::detail::Event::new(row.first_seen, "Sentinel found it")];
    let mut before: Option<(sentinel::grade::Graded, time::OffsetDateTime)> = None;
    let mut oldest_first: Vec<_> = sightings.iter().collect();
    oldest_first.sort_by_key(|sighting| (sighting.seen_at, *sighting.id));
    for sighting in oldest_first {
        let mut then = row.clone();
        then.severity = sighting.severity;
        then.title = sighting.title.clone();
        then.evidence_json = sighting.evidence_json.clone();
        let Ok(finding) = crate::sentinel::reconstruct_finding(&then) else { continue };
        let course = sentinel::grade::Course { now: true, came_back: false };
        let graded = sentinel::grade::finding(&finding, course);
        let at = sighting.seen_at;
        let title = match &before {
            Some((_, last)) if at - *last >= CAME_BACK_AFTER => {
                Some("Sentinel saw it again after a break".to_owned())
            },
            Some((earlier, _)) if earlier.grade != graded.grade => {
                Some(format!("The rules moved it from {} to {}", earlier.grade, graded.grade))
            },
            None | Some(_) => None,
        };
        if let Some(title) = title {
            let shown = finding.title();
            events.push(
                crate::inbox::detail::Event::new(at, title)
                    .text(format!("{shown}. {}", graded.reason)),
            );
        }
        before = Some((graded, at));
    }
    events
}

const fn wanted(kind: database::types::sentinel::SentinelActionKind) -> Option<&'static str> {
    match kind {
        database::types::sentinel::SentinelActionKind::Open => Some("an issue"),
        database::types::sentinel::SentinelActionKind::Comment => Some("a comment on the issue"),
        database::types::sentinel::SentinelActionKind::Reopen => Some("to reopen the issue"),
        database::types::sentinel::SentinelActionKind::Quiet => Some("a note that it stopped"),
        database::types::sentinel::SentinelActionKind::Keep
        | database::types::sentinel::SentinelActionKind::Hold
        | database::types::sentinel::SentinelActionKind::FileIssue
        | database::types::sentinel::SentinelActionKind::Mute
        | database::types::sentinel::SentinelActionKind::Unmute
        | database::types::sentinel::SentinelActionKind::Snooze => None,
    }
}

fn acted(action: &database::queries::sentinel::SentinelAction) -> Vec<crate::inbox::detail::Event> {
    let mut events = Vec::new();
    if let Some(wanted) = wanted(action.kind) {
        events.push(crate::inbox::detail::Event::new(
            action.created_at,
            format!("Sentinel suggested {wanted}"),
        ));
    }
    let reason = action.reason.as_ref().map(|reason| (**reason).to_owned());
    let ended = action.completed_at.unwrap_or(action.created_at);
    let issue = action.issue_number.map_or_else(String::new, |number| format!(" #{}", *number));
    let url = action.issue_url.as_ref().map(|url| (**url).to_owned());
    let title = match action.status {
        database::types::sentinel::SentinelActionStatus::Suggested => return events,
        database::types::sentinel::SentinelActionStatus::Withdrawn => {
            "Sentinel took the suggestion back".to_owned()
        },
        database::types::sentinel::SentinelActionStatus::Enqueued => {
            "It waits for GitHub".to_owned()
        },
        database::types::sentinel::SentinelActionStatus::Succeeded => {
            format!("It is on GitHub, in issue{issue}")
        },
        database::types::sentinel::SentinelActionStatus::Failed => {
            "GitHub didn't take it".to_owned()
        },
        database::types::sentinel::SentinelActionStatus::Recorded => match action.kind {
            database::types::sentinel::SentinelActionKind::Keep => {
                format!("Issue{issue} already tracks it")
            },
            database::types::sentinel::SentinelActionKind::Mute => "Muted".to_owned(),
            database::types::sentinel::SentinelActionKind::Unmute => "Unmuted".to_owned(),
            database::types::sentinel::SentinelActionKind::Snooze => "Snoozed".to_owned(),
            _ => "Sentinel held it back".to_owned(),
        },
    };
    let error = action.error_message.as_ref().map(|error| (**error).to_owned());
    let mut event = crate::inbox::detail::Event::new(ended, title).url(url);
    event.text = reason.or(error);
    events.push(event);
    events
}

fn looked_into(known: &Known) -> Vec<crate::inbox::detail::Event> {
    let mut events = Vec::new();
    if let Some(found) = &known.investigation {
        let title = "The analyst looked into it";
        let mut event = crate::inbox::detail::Event::new(found.finished_at, title)
            .text(found.text.summary.clone());
        event.points = found
            .text
            .causes
            .iter()
            .map(|cause| format!("Found: {}", cause.title))
            .chain(found.sources.iter().map(|cited| format!("Checked: {}", cited.source.text)))
            .collect();
        events.push(event);
    }
    if let Some((explanation, at)) = &known.explanation {
        let mut event = crate::inbox::detail::Event::new(*at, "A model explained it")
            .text(explanation.what_is_happening());
        event.points = vec![
            format!("Suspected: {}", explanation.suspected_component()),
            format!("Look next: {}", explanation.next_diagnostic_step()),
        ];
        events.push(event);
    }
    events
}

fn activity(
    row: &database::queries::sentinel::SentinelFinding,
    sightings: usize,
    known: &Known,
) -> String {
    let max = usize::from(database::queries::sentinel::SIGHTINGS_PER_FINDING_MAX);
    let mut text = match sightings {
        0 => "Sentinel hasn't seen it in a full check yet.".to_owned(),
        1 => "Sentinel saw it in one check.".to_owned(),
        count if count >= max => format!("Sentinel saw it in {max} checks or more."),
        count => format!("Sentinel saw it in {count} checks."),
    };
    if row.stopped {
        text.push_str(" It stopped.");
    } else if *row.absent_sweeps > 0 {
        text.push_str(" The newest check didn't see it.");
    }
    text.push_str(match (&known.investigation, &known.explanation) {
        (Some(_), _) => " The analyst looked into it.",
        (None, Some(_)) => " A model explained it.",
        (None, None) => "",
    });
    let place = row.issue_ref().map_or_else(
        || " It has no issue yet.".to_owned(),
        |issue| format!(" It is in {}#{}.", issue.repo.as_str(), *issue.number),
    );
    text + &place
}

async fn start(
    connection: &mut database::ReadConnection<'_>,
    config: &sentinel::config::Config,
    row: &database::queries::sentinel::SentinelFinding,
    finding: &sentinel::finding::Finding,
    visibilities: &crate::sentinel::suggestions::Visibilities,
) -> Result<(crate::inbox::detail::Start, Option<sentinel::config::Repo>), database::Error> {
    let blocked = |why| Ok((crate::inbox::detail::Start::Blocked(why), None));
    if matches!(
        row.state,
        database::types::sentinel::SentinelFindingState::Muted
            | database::types::sentinel::SentinelFindingState::ClosedNotPlanned
    ) {
        return blocked(ARCHIVED);
    }
    if crate::sentinel::is_filing(connection, &row.fingerprint).await? {
        return Ok((crate::inbox::detail::Start::Queued, None));
    }
    let planned =
        crate::sentinel::filing::plan(connection, config, row, finding, visibilities).await?;
    let filing = match planned {
        crate::sentinel::filing::Planned::Ready(filing) => filing,
        crate::sentinel::filing::Planned::AlreadyOpen => return blocked(TRACKED),
        crate::sentinel::filing::Planned::Unreadable => return blocked(UNREADABLE),
    };
    let repo = filing.write.repo();
    if database::queries::sentinel::control(connection).await?.paused() {
        return Ok((
            crate::inbox::detail::Start::Blocked(crate::inbox::detail::PAUSED),
            Some(repo),
        ));
    }
    let (repository, issue_number) = filing.write.target();
    let verb = filing.verb();
    let is_fixed = matches!(verb, crate::sentinel::filing::Verb::Quiet { .. });
    let ready = crate::inbox::detail::Ready {
        verb,
        repository: repository.to_owned(),
        issue_number,
        labels: filing.labels().to_vec(),
        ending: if is_fixed { String::new() } else { filing.ending(finding, config) },
        digest: Some(if is_fixed { filing.write.digest() } else { filing.digest() }),
        fixed_text: is_fixed.then(|| filing.body().to_owned()),
        warning: None,
    };
    Ok((crate::inbox::detail::Start::Ready(Box::new(ready)), Some(repo)))
}

async fn issue(
    connection: &mut database::ReadConnection<'_>,
    row: &database::queries::sentinel::SentinelFinding,
) -> Result<Option<crate::inbox::detail::Issue>, database::Error> {
    let Some(issue) = row.issue_ref() else {
        return Ok(None);
    };
    let number = i32::try_from(*issue.number)
        .ok()
        .and_then(|number| database::types::PositiveInteger::try_from(number).ok());
    let project_id =
        crate::inbox::sources::Projects::load(connection).await?.id_of_repo(issue.repo.as_str());
    let repository = issue.repo.as_str().to_owned();
    Ok(project_id.zip(number).map(|(project_id, number)| crate::inbox::detail::Issue {
        project_id,
        repository,
        number,
    }))
}

pub(super) async fn read(
    connection: &mut database::ReadConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    around: crate::inbox::detail::Around<'_>,
) -> Result<Option<crate::inbox::detail::Found>, database::Error> {
    let Some(row) = database::queries::sentinel::get_finding(connection, fingerprint).await? else {
        return Ok(None);
    };
    let finding = match crate::sentinel::reconstruct_finding(&row) {
        Ok(finding) => finding,
        Err(error) => {
            tracing::error!(%fingerprint, %error, "the stored finding is unreadable");
            return Ok(None);
        },
    };
    let visibilities = crate::sentinel::suggestions::Visibilities::load(connection).await?;
    let (start, context) = match around.config {
        None => {
            let context = sentinel::render::Context {
                grafana_url: None,
                garimpo_url: None,
                evidence: sentinel::config::EvidencePolicy::Templates,
                audience: sentinel::render::Audience::Public,
                now: row.last_seen,
            };
            (crate::inbox::detail::Start::Blocked(NOT_SET_UP), context)
        },
        Some(config) => {
            let (start, target) = start(connection, config, &row, &finding, &visibilities).await?;
            let filed = row
                .issue_repo
                .as_ref()
                .and_then(|repo| sentinel::config::Repo::parse(repo.as_str()).ok());
            let repo =
                target.or(filed).unwrap_or_else(|| config.route_finding(&finding).repo.clone());
            let context = crate::sentinel::suggestions::render_context(
                config,
                &finding,
                &repo,
                &visibilities,
                row.last_seen,
            );
            (start, context)
        },
    };
    let stored = database::queries::sentinel::explanation_of(connection, fingerprint).await?;
    let known = Known {
        investigation: crate::sentinel::investigation::load(connection, fingerprint).await?,
        explanation: stored.and_then(|stored| {
            crate::sentinel::suggestions::Explained::for_audience(
                &stored.explanation_json,
                context.audience,
            )
            .map(|explanation| (explanation, stored.explained_at))
        }),
    };
    let sightings =
        database::queries::sentinel::list_sightings_for_finding(connection, fingerprint).await?;
    let actions =
        database::queries::sentinel::list_actions_for_finding(connection, fingerprint).await?;
    let Explained { claims, mut sources, offers, origin } =
        explain(&known, &row, &finding, context);
    let problem = sentinel::problem::of(&finding);
    let clean = |text: &str| context.audience.clean(text);
    let no_recommendation = (origin == crate::inbox::detail::Origin::Runbook)
        .then(|| offers.first().map(|offer| offer.summary.clone()))
        .flatten();
    if let Some(runbook) = sentinel::problem::runbook(&finding) {
        sources.push(crate::inbox::detail::Source {
            id: "runbook".to_owned(),
            label: "Runbook".to_owned(),
            text: runbook,
            detail: None,
            url: None,
            at: None,
        });
    }
    let mut events = seen(&row, &sightings);
    events.extend(actions.iter().flat_map(acted));
    events.extend(looked_into(&known));
    Ok(Some(crate::inbox::detail::Found {
        wrong: clean(&problem.what_is_wrong()),
        matters: clean(&problem.matters),
        no_recommendation,
        activity: activity(&row, sightings.len(), &known),
        issue: issue(connection, &row).await?,
        chart: chart(&finding, &sightings),
        claims,
        sources,
        offers,
        recommended: 0,
        chosen: None,
        origin,
        start,
        events,
        can_unmute: row.state == database::types::sentinel::SentinelFindingState::Muted,
    }))
}
