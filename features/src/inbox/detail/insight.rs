const NO_GITHUB: &str = "garimpo needs its GitHub App to file issues.";
const FILED: &str = "An issue already tracks it.";
const DECIDED: &str = "It is dismissed or resolved.";
const COPIED: &str = "The inbox shows its Sentinel finding instead. Start that one.";

const SHOWN_DETAILS_MAX: usize = 4;

fn is_older(insight: &database::queries::insights::Insight) -> bool {
    let options = insight.options.as_slice();
    insight.fingerprint.is_some() && options.iter().all(|option| option.ratings().is_none())
}

fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) { text.to_owned() } else { format!("{text}.") }
}

fn wrong(project: &str, insight: &database::queries::insights::Insight) -> String {
    match &insight.summary {
        Some(summary) if !is_older(insight) => sentence(summary.as_str()),
        _ => sentence(&crate::insights::wording::title(project, insight)),
    }
}

fn harm(insight: &database::queries::insights::Insight) -> &'static str {
    let Some(found) = &insight.fingerprint else {
        return "Someone looked at this and wrote it down to fix it.";
    };
    if found.copied_finding().is_some() {
        return "Sentinel saw this in a running service.";
    }
    let harms = [
        ("fuzz:crash:", "Real input can look like this too, and then the program stops."),
        (
            "fuzz:crash-rate",
            "A run that crashes early tests little, so other problems in this code stay hidden.",
        ),
        (
            "fuzz:no-work",
            "Nothing fuzzes this code in the meantime, and the runs still hold their slots.",
        ),
        ("fuzz:stuck", "The runs hold their slots, but they test the same code again and again."),
        ("fuzz:slower", "A slower target tries fewer inputs, so it finds a problem later."),
        ("mutation:", "A change that breaks this code would pass every test."),
        (
            "metrics:flaky-check",
            "A red result stops meaning that the code is broken, so people run it again instead \
             of reading it.",
        ),
        (
            "metrics:cargo-cache-miss",
            "The check builds the same code again, and the whole run waits for it.",
        ),
        ("metrics:queue-wait", "Every pull request gets its result later while its jobs wait."),
        (
            "metrics:slowest-check",
            "The whole run waits for this check, so every pull request gets its result later.",
        ),
        (
            "metrics:shared-derivation",
            "These checks wait for one build, so every pull request gets its result later.",
        ),
        ("traces:", "People who use this service wait for it, or get an error."),
    ];
    let harm = harms.into_iter().find(|(prefix, _)| found.as_str().starts_with(prefix));
    harm.map_or("It makes the project slower or less reliable to work on.", |(_, harm)| harm)
}

fn expected(insight: &database::queries::insights::Insight) -> Option<String> {
    let stored = insight.expected_impact.as_ref()?.as_str();
    Some(crate::insights::wording::older_impact(stored).unwrap_or_else(|| stored.to_owned()))
}

fn matters(insight: &database::queries::insights::Insight) -> String {
    let harm = harm(insight);
    let Some(expected) = expected(insight) else {
        return harm.to_owned();
    };
    let expected = sentence(&expected);
    if expected.ends_with("lost a week.") {
        return format!("{harm} That is {expected}");
    }
    format!("{harm} What a fix brings: {expected}")
}

const fn first_look(metric: database::types::insights::InsightMetric) -> &'static str {
    match metric {
        database::types::insights::InsightMetric::RunDurationP50
        | database::types::insights::InsightMetric::RunDurationP95
        | database::types::insights::InsightMetric::JobDurationP50
        | database::types::insights::InsightMetric::JobDurationP95 => "the log of a slow run",
        database::types::insights::InsightMetric::QueueWaitP50
        | database::types::insights::InsightMetric::QueueWaitP95
        | database::types::insights::InsightMetric::WorkerUtilisation => {
            "the jobs that the workers ran at that time"
        },
        database::types::insights::InsightMetric::FailureRate
        | database::types::insights::InsightMetric::InfraFailureRate
        | database::types::insights::InsightMetric::CodeFailureRate
        | database::types::insights::InsightMetric::FlakyRate => "the log of the latest failed run",
        database::types::insights::InsightMetric::MutationClusterSurvivors => {
            "the changes that no test notices"
        },
    }
}

fn no_recommendation(insight: &database::queries::insights::Insight) -> Option<String> {
    crate::insights::useful_options(insight).is_empty().then(|| {
        let first = first_look(insight.target.metric());
        format!("garimpo has no fix for this one. Look first at {first}.")
    })
}

fn samples(insight: &database::queries::insights::Insight) -> String {
    let count = u32::try_from(*insight.baseline_sample_count).unwrap_or(0);
    crate::insights::wording::plural(count, "sample", "samples")
}

fn measured(
    insight: &database::queries::insights::Insight,
    base_url: Option<&str>,
) -> Vec<sentinel::solution::Source> {
    let mut sources = Vec::new();
    let mut add = |label: &str, text: String, detail: Option<String>, url: Option<String>| {
        if !text.is_empty() {
            let (id, label) = (format!("i{}", sources.len() + 1), label.to_owned());
            sources.push(sentinel::solution::Source { id, label, text, detail, url });
        }
    };
    let evidence = &insight.evidence;
    let is_fleet = crate::insights::is_about_the_fleet(insight);
    let target = &insight.target;
    let baseline = format!(
        "{}: {} was {} over {}.",
        crate::insights::wording::capitalized(&crate::insights::wording::scope(insight)),
        crate::insights::wording::watched(insight),
        crate::insights::wording::measured(target.metric(), insight.baseline_value),
        samples(insight),
    );
    let is_told = !is_older(insight) && !evidence.summary().is_empty();
    let mut technical = Vec::new();
    if !is_told && !evidence.summary().is_empty() {
        technical.push(evidence.summary().to_owned());
    }
    technical.extend(evidence.metric_name().map(|name| format!("Metric: {name}")));
    technical.extend(evidence.query().map(|query| format!("Query: {query}")));
    let scope = if is_fleet { "fleet".to_owned() } else { target.scope().to_string() };
    technical.push(format!(
        "Baseline: {} of {scope} = {}",
        target.metric(),
        sentinel::config::format_value(insight.baseline_value.get())
    ));
    let mut shown = Vec::new();
    for detail in evidence.details().iter().filter(|_| !is_fleet) {
        if is_told && detail.ends_with('.') && shown.len() < SHOWN_DETAILS_MAX {
            shown.push(detail.clone());
        } else {
            technical.push(detail.clone());
        }
    }
    let technical = Some(technical.join("\n"));
    if is_told {
        add("Measured", evidence.summary().to_owned(), technical, None);
        add("Baseline", baseline, None, None);
    } else {
        add("Measured", baseline, technical, None);
    }
    for detail in shown {
        add("Detail", detail, None, None);
    }
    let link = evidence.link().and_then(|link| match (link.starts_with('/'), base_url) {
        (false, _) => Some(link.to_owned()),
        (true, Some(base)) => Some(format!("{}{link}", base.trim_end_matches('/'))),
        (true, None) => None,
    });
    if let Some(link) = link {
        add("Link", evidence.link_label().unwrap_or("Evidence").to_owned(), None, Some(link));
    }
    sources
}

const fn level(effort: database::types::insights::OptionEffort) -> sentinel::solution::Level {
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
    let metric = insight.target.metric();
    let watched = crate::insights::wording::watched(insight);
    let scope = crate::insights::wording::scope(insight);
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
            "Start from the evidence above, and from what decides {watched} (`{metric}`) of \
             {scope}."
        ),
        what_to_change: match chosen {
            Some(option) => format!("{}\n\n{}\n\n{action}", option.title(), option.tradeoffs()),
            None => action.to_owned(),
        },
        how_to_know_it_worked: format!(
            "Nothing else gets worse. After the issue closes, garimpo measures {watched} \
             (`{metric}`) of {scope} for at least {} days and {} runs, and expects it to improve \
             by {:.0}% from {}.",
            insight.reflect_window_days.days(),
            insight.reflect_min_runs.runs(),
            insight.threshold_ratio.get() * 100.0,
            crate::insights::wording::measured(metric, insight.baseline_value),
        ),
        what_not_to_touch: leave,
    }
}

fn claims(
    project: &str,
    insight: &database::queries::insights::Insight,
    sources: &[sentinel::solution::Source],
) -> Vec<sentinel::solution::Claim> {
    let first = sources.first().map(|source| source.id.clone());
    vec![
        sentinel::solution::Claim {
            text: wrong(project, insight),
            sources: first.into_iter().collect(),
        },
        sentinel::solution::Claim { text: matters(insight), sources: Vec::new() },
    ]
}

fn offers(
    project: &str,
    insight: &database::queries::insights::Insight,
    audience: sentinel::render::Audience,
    base_url: Option<&str>,
    grade: sentinel::grade::Grade,
) -> Vec<crate::inbox::detail::Offer> {
    let sources = measured(insight, base_url);
    let claims = claims(project, insight, &sources);
    let cited: Vec<_> = sources.iter().collect();
    let draft = |chosen: Option<&database::types::insights::InsightOption>| {
        let plan = plan(insight, chosen);
        crate::loops::brief::Draft {
            title: audience.clean(&crate::insights::wording::title(project, insight)),
            body: sentinel::solution::prompt(audience, &claims, &cited, &plan),
        }
    };
    let note = expected(insight);
    let useful = crate::insights::useful_options(insight);
    if useful.is_empty() {
        let title = if insight.fingerprint.is_some() {
            format!("Look for the cause in {}", first_look(insight.target.metric()))
        } else {
            "Do what its author wrote down".to_owned()
        };
        return vec![crate::inbox::detail::Offer {
            option: 0,
            title,
            summary: crate::insights::public_action(insight).to_owned(),
            impact: crate::inbox::detail::Rating { level: Some(impact(grade)), note },
            scope: crate::inbox::detail::Rating::UNRATED,
            risk: crate::inbox::detail::Rating::UNRATED,
            is_runbook: false,
            draft: draft(None),
            checks: Vec::new(),
        }];
    }
    let (recommended, chosen) = (recommended(insight), chosen(insight));
    let mut offers: Vec<_> = useful
        .into_iter()
        .map(|(option, found)| {
            let rated = |level| crate::inbox::detail::Rating::of(self::level(level));
            let ratings = found.ratings();
            crate::inbox::detail::Offer {
                option,
                title: found.title().to_owned(),
                summary: found.tradeoffs().to_owned(),
                impact: crate::inbox::detail::Rating {
                    level: Some(ratings.map_or_else(|| impact(grade), |of| level(of.impact))),
                    note: note.clone().filter(|_| option == recommended),
                },
                scope: rated(ratings.map_or_else(|| found.effort(), |of| of.scope)),
                risk: ratings.map_or(crate::inbox::detail::Rating::UNRATED, |of| rated(of.risk)),
                is_runbook: false,
                draft: draft(Some(found)),
                checks: Vec::new(),
            }
        })
        .collect();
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
    crate::insights::recommended_option(insight).map_or(0, |(index, _)| index)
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
        let metric = insight.target.metric();
        let value = crate::insights::wording::measured(metric, evaluation.result_value());
        let before = crate::insights::wording::measured(metric, insight.baseline_value);
        let watched = crate::insights::wording::watched(insight);
        let watched = crate::insights::wording::capitalized(watched);
        crate::inbox::detail::Event::new(evaluation.evaluated_at(), title)
            .text(format!("{watched} went from {before} to {value}."))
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
    let project = found.project_slug.as_str();
    let repository = format!("{}/{}", found.github_owner.as_str(), found.github_repo.as_str());
    let visibilities = crate::sentinel::suggestions::Visibilities::load(connection).await?;
    let audience = crate::insights::audience(&repository, &visibilities);
    let items = crate::inbox::sources::insight_items(connection, vec![(**insight).clone()]).await?;
    let grade = items.first().map_or(sentinel::grade::Grade::Low, |item| item.ruled.grade);
    let offers = offers(project, insight, audience, around.base_url, grade);
    let sources = measured(insight, None)
        .into_iter()
        .map(|source| crate::inbox::detail::Source::at(source, insight.updated_at));
    let mut sources: Vec<_> = sources.collect();
    if let Some(link) = insight.evidence.link().filter(|link| link.starts_with('/')) {
        sources.push(crate::inbox::detail::Source {
            id: "link".to_owned(),
            label: "Link".to_owned(),
            text: insight.evidence.link_label().unwrap_or("Evidence").to_owned(),
            detail: None,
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
            "garimpo measured it over {}. It is in {}#{}.",
            samples(insight),
            issue.repository,
            *issue.number
        ),
        None => format!("garimpo measured it over {}. It has no issue yet.", samples(insight)),
    };
    let no_recommendation = no_recommendation(insight);
    let origin = match &no_recommendation {
        Some(_) => crate::inbox::detail::Origin::Evidence,
        None => crate::inbox::detail::Origin::Rules,
    };
    Ok(Some(crate::inbox::detail::Found {
        wrong: wrong(project, insight),
        matters: Some(matters(insight)),
        no_recommendation,
        claims: claims(project, insight, &measured(insight, None)),
        sources,
        offers,
        recommended: recommended(insight),
        chosen: chosen(insight),
        origin,
        start: start(&found, around.can_file),
        chart: None,
        activity,
        events: events(insight),
        issue,
        can_unmute: false,
    }))
}

#[cfg(test)]
mod tests {
    fn option(
        title: &str,
        recommended: bool,
        is_rated: bool,
    ) -> database::types::insights::InsightOption {
        let low = database::types::insights::OptionEffort::Low;
        let found = database::types::insights::InsightOption::try_new(
            title.to_owned(),
            "The check gets shorter. Nothing else changes.".to_owned(),
            low,
            recommended,
        )
        .unwrap();
        if !is_rated {
            return found;
        }
        let impact = database::types::insights::OptionEffort::High;
        found.rated(database::types::insights::OptionRatings { impact, scope: low, risk: low })
    }

    fn insight(
        fingerprint: Option<&str>,
        title: &str,
        options: Vec<database::types::insights::InsightOption>,
    ) -> database::queries::insights::Insight {
        let metric = database::types::insights::InsightMetric::JobDurationP95;
        let check = database::types::JobName::try_from("test").unwrap();
        let at = time::OffsetDateTime::UNIX_EPOCH;
        database::queries::insights::Insight {
            id: 1.try_into().unwrap(),
            project_id: 1.try_into().unwrap(),
            signal_kind: database::types::insights::InsightSignalKind::Metrics,
            fingerprint: fingerprint.map(|found| {
                database::types::insights::InsightFingerprint::parse(found.to_owned()).unwrap()
            }),
            target: database::types::insights::InsightTarget::try_new(
                metric,
                database::types::insights::InsightScope::Check(check),
            )
            .unwrap(),
            title: database::types::insights::InsightTitle::parse(title.to_owned()).unwrap(),
            summary: Some(
                database::types::insights::InsightSummary::parse(
                    "Check test takes 7.5 min in a typical run.".to_owned(),
                )
                .unwrap(),
            ),
            action: database::types::insights::InsightAction::parse("Warm the cache".to_owned())
                .unwrap(),
            evidence: database::types::insights::InsightEvidence::try_new(
                database::types::insights::InsightEvidenceInput {
                    summary: "It took 7.5 min in 40 runs.".to_owned(),
                    metric_name: Some("job_duration_p95".to_owned()),
                    query: Some("check=\"test\"".to_owned()),
                    link: Some("/runs/7".to_owned()),
                    link_label: Some("Inspect run #7".to_owned()),
                    sample_count: 40,
                    details: vec![
                        "The longest step is app-0.1.0.".to_owned(),
                        "p95: 723.4 s".to_owned(),
                    ],
                },
            )
            .unwrap(),
            options: database::types::insights::InsightOptions::try_new(options).unwrap(),
            expected_impact: Some(
                database::types::insights::InsightExpectedImpact::parse(
                    "~2340.0 min lost/week".to_owned(),
                )
                .unwrap(),
            ),
            confidence: database::types::insights::InsightConfidence::try_new(0.8).unwrap(),
            rank_score: database::types::insights::InsightRankScore::try_new(7.0).unwrap(),
            chosen_option: None,
            expiry_reason: None,
            previous_insight_id: None,
            recheck_note: None,
            baseline_value: database::types::insights::MetricValue::try_new(metric, 723.4).unwrap(),
            baseline_window_start: at,
            baseline_window_end: at + time::Duration::WEEK,
            baseline_sample_count: 1_240.try_into().unwrap(),
            threshold_ratio: database::types::insights::ThresholdRatio::try_new(0.1).unwrap(),
            reflect_window_days: database::types::insights::ReflectWindowDays::try_new(7).unwrap(),
            reflect_min_runs: database::types::insights::ReflectMinRuns::try_new(50).unwrap(),
            lifecycle: database::types::insights::InsightLifecycle::Open {
                github_issue_number: None,
            },
            resolution: None,
            created_at: at,
            updated_at: at,
        }
    }

    fn offers(found: &database::queries::insights::Insight) -> Vec<crate::inbox::detail::Offer> {
        let audience = sentinel::render::Audience::Private;
        super::offers("acme", found, audience, None, sentinel::grade::Grade::Low)
    }

    const SLOW: Option<&str> = Some("metrics:slowest-check:test");

    #[test]
    fn a_page_says_what_is_wrong_and_folds_the_technical_part() {
        let title = "Check test of acme is 50% over its time budget";
        let options = vec![option("Split check test", false, true), option("Cache it", true, true)];
        let found = insight(SLOW, title, options);
        assert_eq!(super::wrong("acme", &found), "Check test takes 7.5 min in a typical run.");
        assert_eq!(
            super::matters(&found),
            "The whole run waits for this check, so every pull request gets its result later. \
             That is about 39 h lost a week."
        );
        assert_eq!(super::no_recommendation(&found), None);
        let sources = super::measured(&found, Some("https://ci.example/"));
        let texts: Vec<_> = sources.iter().map(|source| source.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "It took 7.5 min in 40 runs.",
                "Check test: the time of the slowest jobs was 12 min over 1,240 samples.",
                "The longest step is app-0.1.0.",
                "Inspect run #7",
            ]
        );
        assert_eq!(sources[3].url.as_deref(), Some("https://ci.example/runs/7"));
        assert_eq!(
            sources[0].detail.as_deref(),
            Some(
                "Metric: job_duration_p95\nQuery: check=\"test\"\n\
                 Baseline: job_duration_p95 of check:test = 723.4\np95: 723.4 s"
            )
        );
        assert!(sources[1..].iter().all(|source| source.detail.is_none()));

        let offers = offers(&found);
        let titles: Vec<_> = offers.iter().map(|offer| offer.title.as_str()).collect();
        assert_eq!(titles, ["Cache it", "Split check test"]);
        let high = Some(sentinel::solution::Level::High);
        let low = Some(sentinel::solution::Level::Low);
        for offer in &offers {
            assert_eq!([offer.impact.level, offer.scope.level, offer.risk.level], [high, low, low]);
        }
        assert_eq!(offers[0].impact.note.as_deref(), Some("about 39 h lost a week"));
        assert_eq!(offers[1].impact.note, None);
        assert_eq!(offers[0].draft.title, title);
    }

    #[test]
    fn a_card_from_an_older_sweep_reads_like_a_new_one() {
        let title = "test exceeds the 5 min budget (median 7.5m uncached)";
        let found = insight(SLOW, title, vec![option("Compare per-step timings", true, false)]);
        let now = "Check test of acme is 50% over its time budget";
        assert_eq!(super::wrong("acme", &found), format!("{now}."));
        let sources = super::measured(&found, None);
        assert_eq!(sources.len(), 1);
        assert!(sources[0].text.starts_with("Check test: the time of the slowest jobs was 12 min"));
        let folded = sources[0].detail.as_deref().unwrap();
        assert!(folded.starts_with("It took 7.5 min in 40 runs.\nMetric:"), "{folded}");
        assert!(folded.contains("The longest step is app-0.1.0."), "{folded}");
        let offers = offers(&found);
        assert_eq!(offers[0].draft.title, now);
        assert_eq!(offers[0].impact.level, Some(sentinel::solution::Level::Low));
        assert_eq!(offers[0].risk, crate::inbox::detail::Rating::UNRATED);
    }

    #[test]
    fn a_card_without_options_says_where_to_look_first() {
        let copy = "logs:sentinel:0123456789abcdef";
        let title = "Address log burst: gateway lost <num> jobs";
        let found = insight(Some(copy), title, Vec::new());
        assert_eq!(super::wrong("acme", &found), "gateway lost … jobs.");
        assert!(super::matters(&found).starts_with("Sentinel saw this in a running service."));
        assert_eq!(
            super::no_recommendation(&found).as_deref(),
            Some("garimpo has no fix for this one. Look first at the log of a slow run.")
        );
        assert_eq!(offers(&found)[0].title, "Look for the cause in the log of a slow run");

        let found = insight(None, "Tests take too long", Vec::new());
        assert_eq!(super::wrong("acme", &found), "Check test takes 7.5 min in a typical run.");
        assert!(super::matters(&found).starts_with("Someone looked at this"));
        let offers = offers(&found);
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].title, "Do what its author wrote down");
        assert_eq!(offers[0].summary, "Warm the cache");
    }

    #[test]
    fn an_option_that_only_says_to_investigate_is_not_a_recommendation() {
        let title = "Check test of acme fails now and then";
        let empty = || option("Investigate and fix the root cause of test flakiness", true, true);
        let found = insight(SLOW, title, vec![empty(), option("Split check test", false, true)]);
        assert_eq!(super::no_recommendation(&found), None);
        assert_eq!(super::recommended(&found), 1);
        let shown = offers(&found);
        assert_eq!(shown.len(), 1);
        assert_eq!((shown[0].option, shown[0].title.as_str()), (1, "Split check test"));

        let mut found = insight(SLOW, title, vec![empty()]);
        assert_eq!(
            super::no_recommendation(&found).as_deref(),
            Some("garimpo has no fix for this one. Look first at the log of a slow run.")
        );
        assert_eq!(offers(&found)[0].title, "Look for the cause in the log of a slow run");

        let chosen = empty().title().to_owned();
        found.chosen_option =
            Some(database::types::insights::InsightTitle::parse(chosen.clone()).unwrap());
        assert_eq!(super::no_recommendation(&found), None);
        assert_eq!(offers(&found)[0].title, chosen);
    }
}
