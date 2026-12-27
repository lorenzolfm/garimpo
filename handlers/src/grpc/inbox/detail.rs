pub(in crate::grpc) fn parse_reason(
    raw: crate::proto::InboxArchiveReason,
) -> Result<database::types::inbox::ArchiveReason, tonic::Status> {
    match raw {
        crate::proto::InboxArchiveReason::Unspecified => {
            Err(crate::grpc::analyses::invalid("reason", "must be given"))
        },
        crate::proto::InboxArchiveReason::NotWorthIt => {
            Ok(database::types::inbox::ArchiveReason::NotWorthIt)
        },
        crate::proto::InboxArchiveReason::Expected => {
            Ok(database::types::inbox::ArchiveReason::Expected)
        },
        crate::proto::InboxArchiveReason::Wrong => Ok(database::types::inbox::ArchiveReason::Wrong),
    }
}

pub(in crate::grpc) fn parse_note(
    raw: &str,
) -> Result<Option<database::types::NonEmptyText>, tonic::Status> {
    let note = raw.trim();
    if note.is_empty() {
        return Ok(None);
    }
    if note.chars().count() > features::inbox::deeds::NOTE_CHARS_MAX {
        return Err(crate::grpc::analyses::invalid("note", "must be at most 1000 characters"));
    }
    if note.chars().any(char::is_control) {
        return Err(crate::grpc::analyses::invalid("note", "must be one line"));
    }
    database::types::NonEmptyText::try_from(note.to_owned())
        .map(Some)
        .map_err(|error| crate::grpc::analyses::invalid("note", error))
}

const fn proto_origin(origin: features::inbox::detail::Origin) -> crate::proto::InboxOrigin {
    match origin {
        features::inbox::detail::Origin::Investigation => crate::proto::InboxOrigin::Investigation,
        features::inbox::detail::Origin::Model => crate::proto::InboxOrigin::Model,
        features::inbox::detail::Origin::Runbook => crate::proto::InboxOrigin::Runbook,
        features::inbox::detail::Origin::Rules => crate::proto::InboxOrigin::Rules,
        features::inbox::detail::Origin::Loop => crate::proto::InboxOrigin::Loop,
        features::inbox::detail::Origin::Evidence => crate::proto::InboxOrigin::Evidence,
    }
}

const fn proto_verb(verb: features::sentinel::filing::Verb) -> crate::proto::InboxVerb {
    match verb {
        features::sentinel::filing::Verb::Open => crate::proto::InboxVerb::Open,
        features::sentinel::filing::Verb::Comment => crate::proto::InboxVerb::Comment,
        features::sentinel::filing::Verb::Reopen => crate::proto::InboxVerb::Reopen,
        features::sentinel::filing::Verb::Quiet { closes: false } => crate::proto::InboxVerb::Note,
        features::sentinel::filing::Verb::Quiet { closes: true } => {
            crate::proto::InboxVerb::NoteAndClose
        },
    }
}

fn proto_rating(rating: features::inbox::detail::Rating) -> crate::proto::InboxRating {
    let level = match rating.level {
        None => crate::proto::SuggestionLevel::Unspecified,
        Some(sentinel::solution::Level::Low) => crate::proto::SuggestionLevel::Low,
        Some(sentinel::solution::Level::Medium) => crate::proto::SuggestionLevel::Medium,
        Some(sentinel::solution::Level::High) => crate::proto::SuggestionLevel::High,
    };
    crate::proto::InboxRating { level: level.into(), note: rating.note.unwrap_or_default() }
}

fn option(option: usize) -> u32 {
    u32::try_from(option).unwrap_or_else(|_| unreachable!("an item has few options"))
}

fn proto_solution(offer: features::inbox::detail::Offer) -> crate::proto::InboxSolution {
    crate::proto::InboxSolution {
        option: option(offer.option),
        title: offer.title,
        summary: offer.summary,
        impact: Some(proto_rating(offer.impact)),
        scope: Some(proto_rating(offer.scope)),
        risk: Some(proto_rating(offer.risk)),
        text: Some(crate::proto::InboxText { title: offer.draft.title, body: offer.draft.body }),
        checks: offer.checks.into_iter().map(crate::grpc::inbox::fix::proto_proposal).collect(),
        is_runbook: offer.is_runbook,
    }
}

fn proto_ready(ready: features::inbox::detail::Ready) -> crate::proto::InboxReady {
    crate::proto::InboxReady {
        verb: proto_verb(ready.verb).into(),
        repository: ready.repository,
        issue_number: ready.issue_number,
        labels: ready.labels,
        ending: ready.ending,
        digest: ready.digest.map(|digest| digest.to_string()),
        fixed_text: ready.fixed_text,
        warning: ready.warning.unwrap_or_default().to_owned(),
    }
}

fn proto_chart(chart: features::inbox::detail::Chart) -> crate::proto::InboxChart {
    crate::proto::InboxChart {
        label: chart.label.to_owned(),
        points: chart
            .points
            .into_iter()
            .map(|(at, value)| crate::proto::ChartPoint {
                unix_seconds: at.unix_timestamp(),
                value,
            })
            .collect(),
        line: chart
            .line
            .map(|line| crate::proto::InboxChartLine { label: line.label, value: line.value }),
    }
}

fn proto_source(source: features::inbox::detail::Source) -> crate::proto::InboxSource {
    crate::proto::InboxSource {
        id: source.id,
        label: source.label,
        text: source.text,
        url: source.url,
        at: source.at.map(crate::grpc::timestamp),
        technical_detail: source.detail.unwrap_or_default(),
    }
}

fn proto_event(
    event: features::inbox::detail::Event,
    people: &std::collections::BTreeMap<database::types::AdminUserId, String>,
) -> crate::proto::InboxEvent {
    let email = event.actor.admin().and_then(|admin| people.get(&admin));
    crate::proto::InboxEvent {
        at: Some(crate::grpc::timestamp(event.at)),
        title: event.title,
        text: event.text.unwrap_or_default(),
        points: event.points,
        url: event.url,
        is_by_person: matches!(event.actor, features::inbox::detail::Actor::Person(_)),
        email: email.cloned().unwrap_or_default(),
    }
}

fn proto_neighbour(neighbour: features::inbox::detail::Neighbour) -> crate::proto::InboxNeighbour {
    crate::proto::InboxNeighbour {
        item: Some(crate::grpc::inbox::proto_ref(&neighbour.id)),
        title: neighbour.title,
    }
}

fn proto_same_problem(other: features::inbox::problem::Other) -> crate::proto::InboxSameProblem {
    crate::proto::InboxSameProblem {
        item: Some(crate::grpc::inbox::proto_ref(&other.id)),
        title: other.title,
        is_under_way: other.is_under_way,
    }
}

pub(in crate::grpc) fn proto_detail(
    page: features::inbox::detail::Page,
) -> crate::proto::GetInboxItemResponse {
    let features::inbox::detail::Page { detail, people, previous, next } = page;
    let start = match detail.start {
        features::inbox::detail::Start::Ready(ready) => {
            crate::proto::get_inbox_item_response::Start::Ready(proto_ready(*ready))
        },
        features::inbox::detail::Start::Queued => {
            crate::proto::get_inbox_item_response::Start::Queued(())
        },
        features::inbox::detail::Start::Blocked(why) => {
            crate::proto::get_inbox_item_response::Start::BlockedReason(why.to_owned())
        },
    };
    crate::proto::GetInboxItemResponse {
        member: Some(crate::grpc::inbox::proto_member(detail.item)),
        goal: detail.goal,
        claims: detail
            .claims
            .into_iter()
            .map(|claim| crate::proto::InboxClaim { text: claim.text, source_ids: claim.sources })
            .collect(),
        sources: detail.sources.into_iter().map(proto_source).collect(),
        solutions: detail.offers.into_iter().map(proto_solution).collect(),
        recommended_option: option(detail.recommended),
        chosen_option: detail.chosen.map(option),
        origin: proto_origin(detail.origin).into(),
        start: Some(start),
        chart: detail.chart.map(proto_chart),
        activity: detail.activity,
        events: detail.events.into_iter().map(|event| proto_event(event, &people)).collect(),
        is_hearted: detail.is_hearted,
        previous: previous.map(proto_neighbour),
        next: next.map(proto_neighbour),
        plan: detail.plan.map(crate::grpc::inbox::fix::proto_plan),
        fix: detail.fix.map(crate::grpc::inbox::fix::proto_fix),
        can_unmute: detail.can_unmute,
        same_problem: detail.same_problem.into_iter().map(proto_same_problem).collect(),
        covering_fingerprint: detail
            .covered_by
            .map(database::types::sentinel::SentinelFingerprint::into_string),
        what_is_wrong: detail.wrong,
        why_it_matters: detail.matters.unwrap_or_default(),
        no_recommendation: detail.no_recommendation.unwrap_or_default(),
    }
}
