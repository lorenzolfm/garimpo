const NO_GITHUB: &str = "garimpo needs its GitHub App to file issues.";
const FILED: &str = "An issue already tracks it.";
const DECIDED: &str = "It is dismissed or resolved.";
const COPIED: &str = "The inbox shows its Sentinel finding instead. Start that one.";

fn measured(
    insight: &database::queries::insights::Insight,
    base_url: Option<&str>,
) -> Vec<sentinel::solution::Source> {
    let mut sources = Vec::new();
    let mut add = |label: &str, text: &str, url: Option<String>| {
        if !text.is_empty() {
            let id = format!("i{}", sources.len() + 1);
            let (label, text) = (label.to_owned(), text.to_owned());
            sources.push(sentinel::solution::Source { id, label, text, url });
        }
    };
    let evidence = &insight.evidence;
    let is_fleet = crate::insights::is_about_the_fleet(insight);
    let scope = if is_fleet { "the fleet".to_owned() } else { insight.target.scope().to_string() };
    let baseline = format!(
        "{} of {scope} was {} over {} samples",
        insight.target.metric(),
        sentinel::config::format_value(insight.baseline_value.get()),
        *insight.baseline_sample_count,
    );
    let link = evidence.link().and_then(|link| match (link.starts_with('/'), base_url) {
        (false, _) => Some(link.to_owned()),
        (true, Some(base)) => Some(format!("{}{link}", base.trim_end_matches('/'))),
        (true, None) => None,
    });
    add("Measured", evidence.summary(), None);
    add("Baseline", &baseline, None);
    if let Some(link) = link {
        add("Link", evidence.link_label().unwrap_or("Evidence"), Some(link));
    }
    add("Query", &evidence.query().map_or_default(sentinel::render::code), None);
    if !is_fleet {
        for detail in evidence.details() {
            add("Detail", detail, None);
        }
    }
    sources
}

const fn effort(effort: database::types::insights::OptionEffort) -> sentinel::solution::Level {
    match effort {
        database::types::insights::OptionEffort::Low => sentinel::solution::Level::Low,
        database::types::insights::OptionEffort::Medium => sentinel::solution::Level::Medium,
        database::types::insights::OptionEffort::High => sentinel::solution::Level::High,
    }
}

const fn impact(grade: sentinel::grade::Grade) -> sentinel::solution::Level {
    match grade {
        sentinel::grade::Grade::Low => sentinel::solution::Level::Low,
        sentinel::grade::Grade::Medium => sentinel::solution::Level::Medium,
        sentinel::grade::Grade::High | sentinel::grade::Grade::Critical => {
            sentinel::solution::Level::High
        },
    }
}

fn plan(
    insight: &database::queries::insights::Insight,
    chosen: Option<&database::types::insights::InsightOption>,
) -> sentinel::solution::Plan {
    let action = crate::insights::public_action(insight);
    let is_fleet = crate::insights::is_about_the_fleet(insight);
    let scope = if is_fleet { "the fleet".to_owned() } else { insight.target.scope().to_string() };
    let others: Vec<String> = insight
        .options
        .as_slice()
        .iter()
        .filter(|other| chosen.is_some_and(|chosen| chosen.title() != other.title()))
        .map(|other| format!("- {}: {}", other.title(), other.tradeoffs()))
        .collect();
    let mut leave = "Leave code that the evidence doesn't point to as it is.".to_owned();
    if !others.is_empty() {
        leave.push_str("\n\nThese are other options, which this one replaces:\n\n");
        leave.push_str(&others.join("\n"));
    }
    sentinel::solution::Plan {
        where_to_look: format!(
            "Start from the evidence above, and from what decides `{}` of `{scope}`.",
            insight.target.metric()
        ),
        what_to_change: match chosen {
            Some(option) => format!("{}\n\n{}\n\n{action}", option.title(), option.tradeoffs()),
            None => action.to_owned(),
        },
        how_to_know_it_worked: format!(
            "Nothing else gets worse. After the issue closes, garimpo measures `{}` of `{scope}` \
             for at least {} days and {} runs, and expects it to improve by {:.0}% from {}.",
            insight.target.metric(),
            insight.reflect_window_days.days(),
            insight.reflect_min_runs.runs(),
            insight.threshold_ratio.get() * 100.0,
            sentinel::config::format_value(insight.baseline_value.get()),
        ),
        what_not_to_touch: leave,
    }
}

fn claims(
    insight: &database::queries::insights::Insight,
    sources: &[sentinel::solution::Source],
) -> Vec<sentinel::solution::Claim> {
    let first = sources.first().map(|source| source.id.clone());
    let about = insight
        .summary
        .as_ref()
        .map_or_else(|| crate::insights::public_action(insight), |summary| summary.as_str());
    let mut claims = vec![sentinel::solution::Claim {
        text: about.to_owned(),
        sources: first.into_iter().collect(),
    }];
    if let Some(expected) = &insight.expected_impact {
        claims.push(sentinel::solution::Claim {
            text: format!("Expected impact: {}", expected.as_str()),
            sources: Vec::new(),
        });
    }
    claims
}

fn offers(
    insight: &database::queries::insights::Insight,
    audience: sentinel::render::Audience,
    base_url: Option<&str>,
    grade: sentinel::grade::Grade,
) -> Vec<crate::inbox::detail::Offer> {
    let sources = measured(insight, base_url);
    let claims = claims(insight, &sources);
    let cited: Vec<_> = sources.iter().collect();
    let draft = |chosen: Option<&database::types::insights::InsightOption>| {
        let plan = plan(insight, chosen);
        crate::loops::brief::Draft {
            title: audience.clean(insight.title.as_str()),
            body: sentinel::solution::prompt(audience, &claims, &cited, &plan),
        }
    };
    let impact = crate::inbox::detail::Rating {
        level: Some(impact(grade)),
        note: insight.expected_impact.as_ref().map(|impact| impact.as_str().to_owned()),
    };
    if insight.options.as_slice().is_empty() {
        return vec![crate::inbox::detail::Offer {
            option: 0,
            title: "Do what garimpo suggests".to_owned(),
            summary: crate::insights::public_action(insight).to_owned(),
            impact,
            scope: crate::inbox::detail::Rating::UNRATED,
            risk: crate::inbox::detail::Rating::UNRATED,
            draft: draft(None),
            checks: Vec::new(),
        }];
    }
    let mut offers: Vec<_> = insight
        .options
        .as_slice()
        .iter()
        .enumerate()
        .map(|(option, found)| crate::inbox::detail::Offer {
            option,
            title: found.title().to_owned(),
            summary: found.tradeoffs().to_owned(),
            impact: impact.clone(),
            scope: crate::inbox::detail::Rating::of(effort(found.effort())),
            risk: crate::inbox::detail::Rating::UNRATED,
            draft: draft(Some(found)),
            checks: Vec::new(),
        })
        .collect();
    let (recommended, chosen) = (recommended(insight), chosen(insight));
    offers.sort_by_key(|offer| {
        (offer.option != recommended, Some(offer.option) != chosen, offer.option)
    });
    offers.truncate(sentinel::solution::SOLUTIONS_MAX);
    offers
}

fn chosen(insight: &database::queries::insights::Insight) -> Option<usize> {
    let title = insight.chosen_option.as_ref()?;
    let options = insight.options.as_slice();
    options.iter().position(|option| option.title() == title.as_str())
}

fn recommended(insight: &database::queries::insights::Insight) -> usize {
    insight
        .options
        .as_slice()
        .iter()
        .position(database::types::insights::InsightOption::recommended)
        .unwrap_or(0)
}

fn start(
    found: &database::queries::insights::InsightWithProject,
    can_file: bool,
) -> crate::inbox::detail::Start {
    let insight = &found.insight;
    match insight.lifecycle {
        database::types::insights::InsightLifecycle::Open { github_issue_number: None }
            if insight.resolution.is_none() => {},
        database::types::insights::InsightLifecycle::Open { github_issue_number: Some(_) }
        | database::types::insights::InsightLifecycle::Tracking { .. } => {
            return crate::inbox::detail::Start::Blocked(FILED);
        },
        _ => return crate::inbox::detail::Start::Blocked(DECIDED),
    }
    if insight.is_copy() {
        return crate::inbox::detail::Start::Blocked(COPIED);
    }
    if !can_file {
        return crate::inbox::detail::Start::Blocked(NO_GITHUB);
    }
    crate::inbox::detail::Start::Ready(Box::new(crate::inbox::detail::Ready {
        verb: crate::sentinel::filing::Verb::Open,
        repository: format!("{}/{}", found.github_owner.as_str(), found.github_repo.as_str()),
        issue_number: None,
        labels: crate::insights::issue_labels(insight),
        ending: String::new(),
        digest: None,
        fixed_text: None,
        warning: None,
    }))
}

fn events(insight: &database::queries::insights::Insight) -> Vec<crate::inbox::detail::Event> {
    let mut events = vec![crate::inbox::detail::Event::new(insight.created_at, "garimpo found it")];
    if let Some(resolution) = &insight.resolution {
        events.push(
            crate::inbox::detail::Event::new(resolution.at, "Resolved by itself")
                .text((*resolution.reason).to_owned()),
        );
    }
    let measuring =
        |at| crate::inbox::detail::Event::new(at, "The issue was closed, so garimpo measures it");
    let ended = |evaluation: &database::types::insights::InsightEvaluation, title: &str| {
        let value = sentinel::config::format_value(evaluation.result_value().get());
        let before = sentinel::config::format_value(insight.baseline_value.get());
        crate::inbox::detail::Event::new(evaluation.evaluated_at(), title)
            .text(format!("{} went from {before} to {value}.", insight.target.metric()))
    };
    match &insight.lifecycle {
        database::types::insights::InsightLifecycle::Open { .. }
        | database::types::insights::InsightLifecycle::Dismissed { .. } => {},
        database::types::insights::InsightLifecycle::Tracking { tracking_started_at, .. } => {
            events.push(measuring(*tracking_started_at));
        },
        database::types::insights::InsightLifecycle::Improved {
            tracking_started_at,
            evaluation,
            ..
        } => events.extend([measuring(*tracking_started_at), ended(evaluation, "It improved")]),
        database::types::insights::InsightLifecycle::NoChange {
            tracking_started_at,
            evaluation,
            ..
        } => events.extend([measuring(*tracking_started_at), ended(evaluation, "Nothing changed")]),
        database::types::insights::InsightLifecycle::Worse {
            tracking_started_at,
            evaluation,
            ..
        } => events.extend([measuring(*tracking_started_at), ended(evaluation, "It got worse")]),
    }
    events
}

pub(super) async fn read(
    connection: &mut database::ReadConnection<'_>,
    id: database::types::InsightId,
    around: crate::inbox::detail::Around<'_>,
) -> Result<Option<crate::inbox::detail::Found>, database::Error> {
    let Some(found) = database::queries::insights::get_insight_with_project(connection, id).await?
    else {
        return Ok(None);
    };
    let insight = &found.insight;
    let repository = format!("{}/{}", found.github_owner.as_str(), found.github_repo.as_str());
    let visibilities = crate::sentinel::suggestions::Visibilities::load(connection).await?;
    let audience = crate::insights::audience(&repository, &visibilities);
    let items = crate::inbox::sources::insight_items(connection, vec![(**insight).clone()]).await?;
    let grade = items.first().map_or(sentinel::grade::Grade::Low, |item| item.ruled.grade);
    let offers = offers(insight, audience, around.base_url, grade);
    let sources = measured(insight, None)
        .into_iter()
        .map(|source| crate::inbox::detail::Source::at(source, insight.updated_at));
    let mut sources: Vec<_> = sources.collect();
    if let Some(link) = insight.evidence.link().filter(|link| link.starts_with('/')) {
        sources.push(crate::inbox::detail::Source {
            id: "link".to_owned(),
            label: "Link".to_owned(),
            text: insight.evidence.link_label().unwrap_or("Evidence").to_owned(),
            url: Some(link.to_owned()),
            at: Some(insight.updated_at),
        });
    }
    let issue = insight.lifecycle.github_issue_number().map(|number| crate::inbox::detail::Issue {
        project_id: insight.project_id,
        repository,
        number,
    });
    let activity = match &issue {
        Some(issue) => format!(
            "garimpo measured it over {} samples. It is in {}#{}.",
            *insight.baseline_sample_count, issue.repository, *issue.number
        ),
        None => format!(
            "garimpo measured it over {} samples. It has no issue yet.",
            *insight.baseline_sample_count
        ),
    };
    Ok(Some(crate::inbox::detail::Found {
        claims: claims(insight, &measured(insight, None)),
        sources,
        offers,
        recommended: recommended(insight),
        chosen: chosen(insight),
        origin: crate::inbox::detail::Origin::Rules,
        start: start(&found, around.can_file),
        chart: None,
        activity,
        events: events(insight),
        issue,
        can_unmute: false,
    }))
}
