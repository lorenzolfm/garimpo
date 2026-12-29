pub(super) mod detail;
pub(super) mod fix;

const SEARCH_CHARS_MAX: usize = 200;
const GROUP_CHARS_MAX: usize = 200;

pub(super) const fn proto_kind(kind: features::inbox::item::Kind) -> crate::proto::InboxKind {
    match kind {
        features::inbox::item::Kind::Finding => crate::proto::InboxKind::Finding,
        features::inbox::item::Kind::Insight => crate::proto::InboxKind::Insight,
        features::inbox::item::Kind::Suggestion => crate::proto::InboxKind::Suggestion,
    }
}

pub(super) const fn proto_grade(grade: sentinel::grade::Grade) -> crate::proto::InboxGrade {
    match grade {
        sentinel::grade::Grade::Low => crate::proto::InboxGrade::Low,
        sentinel::grade::Grade::Medium => crate::proto::InboxGrade::Medium,
        sentinel::grade::Grade::High => crate::proto::InboxGrade::High,
        sentinel::grade::Grade::Critical => crate::proto::InboxGrade::Critical,
    }
}

const fn proto_state(state: features::inbox::item::State) -> crate::proto::InboxState {
    match state {
        features::inbox::item::State::ReadyForReview => crate::proto::InboxState::ReadyForReview,
        features::inbox::item::State::Suggested => crate::proto::InboxState::Suggested,
        features::inbox::item::State::Held => crate::proto::InboxState::Held,
        features::inbox::item::State::Reflect => crate::proto::InboxState::Reflect,
        features::inbox::item::State::Filing => crate::proto::InboxState::Filing,
        features::inbox::item::State::Filed => crate::proto::InboxState::Filed,
        features::inbox::item::State::InProgress => crate::proto::InboxState::InProgress,
        features::inbox::item::State::Measuring => crate::proto::InboxState::Measuring,
        features::inbox::item::State::Snoozed => crate::proto::InboxState::Snoozed,
        features::inbox::item::State::Muted => crate::proto::InboxState::Muted,
        features::inbox::item::State::Closed => crate::proto::InboxState::Closed,
        features::inbox::item::State::Stopped => crate::proto::InboxState::Stopped,
        features::inbox::item::State::Resolved => crate::proto::InboxState::Resolved,
        features::inbox::item::State::Dismissed => crate::proto::InboxState::Dismissed,
        features::inbox::item::State::GotWorse => crate::proto::InboxState::GotWorse,
        features::inbox::item::State::NotFixed => crate::proto::InboxState::NotFixed,
        features::inbox::item::State::CheckNow => crate::proto::InboxState::CheckNow,
        features::inbox::item::State::CantTell => crate::proto::InboxState::CantTell,
        features::inbox::item::State::Verifying => crate::proto::InboxState::Verifying,
        features::inbox::item::State::Fixed => crate::proto::InboxState::Fixed,
    }
}

const fn parse_state(state: crate::proto::InboxState) -> Option<features::inbox::item::State> {
    match state {
        crate::proto::InboxState::Unspecified => None,
        crate::proto::InboxState::ReadyForReview => {
            Some(features::inbox::item::State::ReadyForReview)
        },
        crate::proto::InboxState::Suggested => Some(features::inbox::item::State::Suggested),
        crate::proto::InboxState::Held => Some(features::inbox::item::State::Held),
        crate::proto::InboxState::Reflect => Some(features::inbox::item::State::Reflect),
        crate::proto::InboxState::Filing => Some(features::inbox::item::State::Filing),
        crate::proto::InboxState::Filed => Some(features::inbox::item::State::Filed),
        crate::proto::InboxState::InProgress => Some(features::inbox::item::State::InProgress),
        crate::proto::InboxState::Measuring => Some(features::inbox::item::State::Measuring),
        crate::proto::InboxState::Snoozed => Some(features::inbox::item::State::Snoozed),
        crate::proto::InboxState::Muted => Some(features::inbox::item::State::Muted),
        crate::proto::InboxState::Closed => Some(features::inbox::item::State::Closed),
        crate::proto::InboxState::Stopped => Some(features::inbox::item::State::Stopped),
        crate::proto::InboxState::Resolved => Some(features::inbox::item::State::Resolved),
        crate::proto::InboxState::Dismissed => Some(features::inbox::item::State::Dismissed),
        crate::proto::InboxState::GotWorse => Some(features::inbox::item::State::GotWorse),
        crate::proto::InboxState::NotFixed => Some(features::inbox::item::State::NotFixed),
        crate::proto::InboxState::CheckNow => Some(features::inbox::item::State::CheckNow),
        crate::proto::InboxState::CantTell => Some(features::inbox::item::State::CantTell),
        crate::proto::InboxState::Verifying => Some(features::inbox::item::State::Verifying),
        crate::proto::InboxState::Fixed => Some(features::inbox::item::State::Fixed),
    }
}

pub(super) const fn parse_grade(grade: crate::proto::InboxGrade) -> Option<sentinel::grade::Grade> {
    match grade {
        crate::proto::InboxGrade::Unspecified => None,
        crate::proto::InboxGrade::Low => Some(sentinel::grade::Grade::Low),
        crate::proto::InboxGrade::Medium => Some(sentinel::grade::Grade::Medium),
        crate::proto::InboxGrade::High => Some(sentinel::grade::Grade::High),
        crate::proto::InboxGrade::Critical => Some(sentinel::grade::Grade::Critical),
    }
}

pub(super) fn parse_ref(
    raw: &crate::grpc::whole::public::InboxRef,
) -> Result<features::inbox::item::ItemId, tonic::Status> {
    match raw.kind {
        crate::proto::InboxKind::Unspecified => {
            Err(crate::grpc::analyses::invalid("item.kind", "must be given"))
        },
        crate::proto::InboxKind::Finding => raw
            .id
            .parse()
            .map(features::inbox::item::ItemId::Finding)
            .map_err(|error| crate::grpc::analyses::invalid("item.id", error)),
        crate::proto::InboxKind::Insight => raw
            .id
            .parse::<i64>()
            .ok()
            .and_then(|id| database::types::InsightId::try_from(id).ok())
            .map(features::inbox::item::ItemId::Insight)
            .ok_or_else(|| crate::grpc::analyses::invalid("item.id", "must be a positive number")),
        crate::proto::InboxKind::Suggestion => crate::grpc::domain::parse_uuid("item.id", &raw.id)
            .map(features::inbox::item::ItemId::Suggestion),
    }
}

fn given(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

pub(super) fn parse_query(
    raw: crate::grpc::whole::public::ListInboxRequest,
) -> Result<features::inbox::view::Query, tonic::Status> {
    let tray = match raw.tray {
        crate::proto::InboxTray::Unspecified => {
            return Err(crate::grpc::analyses::invalid("tray", "must be given"));
        },
        crate::proto::InboxTray::NeedsYou => features::inbox::item::Tray::NeedsYou,
        crate::proto::InboxTray::InFlight => features::inbox::item::Tray::InFlight,
        crate::proto::InboxTray::Snoozed => features::inbox::item::Tray::Snoozed,
        crate::proto::InboxTray::Done => features::inbox::item::Tray::Done,
    };
    if raw.search.chars().count() > SEARCH_CHARS_MAX {
        return Err(crate::grpc::analyses::invalid("search", "must be at most 200 characters"));
    }
    if raw.group.chars().count() > GROUP_CHARS_MAX {
        return Err(crate::grpc::analyses::invalid("group", "must be at most 200 characters"));
    }
    let skip = usize::try_from(raw.skip)
        .map_err(|_| crate::grpc::analyses::invalid("skip", "is too large"))?;
    Ok(features::inbox::view::Query {
        tray,
        filter: features::inbox::view::Filter {
            search: raw.search,
            project: given(raw.project_slug),
            kind: match raw.kind {
                crate::proto::InboxKind::Unspecified => None,
                crate::proto::InboxKind::Finding => Some(features::inbox::item::Kind::Finding),
                crate::proto::InboxKind::Insight => Some(features::inbox::item::Kind::Insight),
                crate::proto::InboxKind::Suggestion => {
                    Some(features::inbox::item::Kind::Suggestion)
                },
            },
            grade: parse_grade(raw.grade),
            state: parse_state(raw.state),
        },
        grouping: match raw.grouping {
            crate::proto::InboxGrouping::Unspecified | crate::proto::InboxGrouping::Goal => {
                features::inbox::view::Grouping::Goal
            },
            crate::proto::InboxGrouping::Project => features::inbox::view::Grouping::Project,
        },
        group: given(raw.group),
        skip,
    })
}

fn proto_ref(id: &features::inbox::item::ItemId) -> crate::proto::InboxRef {
    crate::proto::InboxRef { kind: proto_kind(id.kind()).into(), id: id.text() }
}

fn proto_member(item: features::inbox::item::Item) -> crate::proto::InboxMember {
    let id = proto_ref(&item.id);
    let chosen = item
        .choice
        .map_or(crate::proto::InboxGrade::Unspecified, |choice| proto_grade(choice.grade));
    crate::proto::InboxMember {
        item: Some(id),
        title: item.title,
        subject: item.subject.unwrap_or_default(),
        probe: item.probe.unwrap_or_default(),
        project_slug: item.project.unwrap_or_default(),
        loop_name: match item.goal {
            features::inbox::item::Goal::Loop { name, .. } => name,
            features::inbox::item::Goal::Reliability
            | features::inbox::item::Goal::Delivery
            | features::inbox::item::Goal::Tests
            | features::inbox::item::Goal::Performance => String::new(),
        },
        state: proto_state(item.state).into(),
        note: item.note.unwrap_or_default(),
        grade: proto_grade(item.grade).into(),
        reason: item.reason,
        ruled_grade: proto_grade(item.ruled.grade).into(),
        chosen_grade: chosen.into(),
        started_at: Some(crate::grpc::timestamp(item.started_at)),
        changed_at: Some(crate::grpc::timestamp(item.changed_at)),
        issue_url: item.issue_url.unwrap_or_default(),
        stopped_at: item.stopped_at.map(crate::grpc::timestamp),
        comebacks: item.comebacks,
        recommended_fix: item.fix.unwrap_or_default(),
    }
}

pub(super) fn proto_row(row: features::inbox::view::Row) -> crate::proto::InboxRow {
    crate::proto::InboxRow {
        title: row.title,
        shares_cause: row.shares_cause,
        grade: proto_grade(row.grade).into(),
        reason: row.reason,
        started_at: Some(crate::grpc::timestamp(row.started_at)),
        members: row.members.into_iter().map(proto_member).collect(),
        problems: row.problems,
        recommended_fix: row.fix.unwrap_or_default(),
        note: row.note.unwrap_or_default(),
        is_event: row.is_event,
    }
}

pub(super) fn proto_check(check: features::checks::SourceCheck) -> crate::proto::InboxCheck {
    assert!(check.checked_at.is_some() || check.failure.is_some());
    let source = match check.source {
        database::types::inbox::CheckSource::Sentinel => crate::proto::InboxCheckSource::Sentinel,
        database::types::inbox::CheckSource::Insights => crate::proto::InboxCheckSource::Insights,
    };
    crate::proto::InboxCheck {
        source: source.into(),
        checked_at: check.checked_at.map(crate::grpc::timestamp),
        failure: check.failure.map(|failure| crate::proto::InboxCheckFailure {
            since: Some(crate::grpc::timestamp(failure.since)),
            error: failure.error.to_string(),
        }),
    }
}

fn proto_group(card: features::inbox::view::Card) -> crate::proto::InboxGroup {
    crate::proto::InboxGroup {
        key: card.group.key(),
        name: card.group.name().to_owned(),
        suggested: card.suggested,
        in_progress: card.in_progress,
        ready_for_review: card.ready_for_review,
        new_by_day: card.new_by_day.to_vec(),
        rows_total: card.rows_total,
        rows: card.rows.into_iter().map(proto_row).collect(),
        held: card.held,
    }
}

pub(super) fn proto_summary(
    inbox: features::inbox::InboxSummary,
) -> crate::proto::GetInboxSummaryResponse {
    let summary = inbox.summary;
    crate::proto::GetInboxSummaryResponse {
        act_now: summary.act_now,
        needs_you: summary.needs_you,
        in_flight: summary.in_flight,
        snoozed: summary.snoozed,
        done: summary.done,
        pending_by_kind: Some(crate::proto::InboxKindCounts {
            findings: summary.findings,
            insights: summary.insights,
            suggestions: summary.suggestions,
        }),
        is_partial: !inbox.missing.is_empty(),
        missing: inbox.missing.into_iter().map(|kind| proto_kind(kind).into()).collect(),
        is_cut: inbox.is_cut,
        sentinel_paused: inbox.paused,
    }
}

pub(super) fn proto_inbox(
    inbox: features::inbox::Inbox<features::inbox::view::View>,
) -> crate::proto::ListInboxResponse {
    let view = inbox.view;
    let count = |wanted: features::inbox::item::Tray| {
        view.counts.iter().find(|(tray, _)| *tray == wanted).map_or(0, |(_, count)| *count)
    };
    crate::proto::ListInboxResponse {
        needs_you: count(features::inbox::item::Tray::NeedsYou),
        in_flight: count(features::inbox::item::Tray::InFlight),
        done: count(features::inbox::item::Tray::Done),
        snoozed: count(features::inbox::item::Tray::Snoozed),
        act_now: view.act_now.into_iter().map(proto_row).collect(),
        act_now_total: view.act_now_total,
        groups: view.cards.into_iter().map(proto_group).collect(),
        project_slugs: view.projects,
        missing: inbox.missing.into_iter().map(|kind| proto_kind(kind).into()).collect(),
        is_cut: inbox.is_cut,
        sentinel_paused: inbox.paused,
        checks: inbox.checks.into_iter().map(proto_check).collect(),
        stopped: view.stopped.into_iter().map(proto_row).collect(),
        stopped_total: view.stopped_total,
    }
}
