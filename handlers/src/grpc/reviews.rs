pub(super) const fn proto_level(
    level: database::types::loops::SuggestionLevel,
) -> crate::proto::SuggestionLevel {
    match level {
        database::types::loops::SuggestionLevel::Low => crate::proto::SuggestionLevel::Low,
        database::types::loops::SuggestionLevel::Medium => crate::proto::SuggestionLevel::Medium,
        database::types::loops::SuggestionLevel::High => crate::proto::SuggestionLevel::High,
    }
}

pub(super) fn proto_points(points: &serde_json::Value) -> Vec<crate::proto::ChartPoint> {
    let points = points.as_array().map_or(&[][..], Vec::as_slice);
    points
        .iter()
        .filter_map(|point| {
            Some(crate::proto::ChartPoint {
                unix_seconds: point.get(0)?.as_i64()?,
                value: point.get(1)?.as_f64()?,
            })
        })
        .collect()
}

const fn proto_proposal_state(
    state: database::queries::analyses::ProposalState,
) -> crate::proto::ProposedProbeState {
    match state {
        database::queries::analyses::ProposalState::Open => crate::proto::ProposedProbeState::Open,
        database::queries::analyses::ProposalState::Accepted => {
            crate::proto::ProposedProbeState::Accepted
        },
        database::queries::analyses::ProposalState::Rejected => {
            crate::proto::ProposedProbeState::Rejected
        },
    }
}

const fn proto_insight_state(
    state: database::queries::analyses::InsightState,
) -> crate::proto::AnalystInsightState {
    match state {
        database::queries::analyses::InsightState::Open => crate::proto::AnalystInsightState::Open,
        database::queries::analyses::InsightState::Dismissed => {
            crate::proto::AnalystInsightState::Dismissed
        },
        database::queries::analyses::InsightState::Filed => {
            crate::proto::AnalystInsightState::Filed
        },
        database::queries::analyses::InsightState::Measuring => {
            crate::proto::AnalystInsightState::Measuring
        },
        database::queries::analyses::InsightState::Closed => {
            crate::proto::AnalystInsightState::Closed
        },
        database::queries::analyses::InsightState::Measured(outcome) => match outcome {
            database::types::analyses::AnalystInsightOutcome::Improved => {
                crate::proto::AnalystInsightState::Improved
            },
            database::types::analyses::AnalystInsightOutcome::NoChange => {
                crate::proto::AnalystInsightState::NoChange
            },
            database::types::analyses::AnalystInsightOutcome::Worse => {
                crate::proto::AnalystInsightState::Worse
            },
            database::types::analyses::AnalystInsightOutcome::Unclear => {
                crate::proto::AnalystInsightState::Unclear
            },
        },
    }
}

const fn proto_dismissal(
    dismissal: database::types::analyses::InsightDismissal,
) -> crate::proto::InsightDismissal {
    match dismissal {
        database::types::analyses::InsightDismissal::Wrong => crate::proto::InsightDismissal::Wrong,
        database::types::analyses::InsightDismissal::Known => crate::proto::InsightDismissal::Known,
        database::types::analyses::InsightDismissal::NotWorthIt => {
            crate::proto::InsightDismissal::NotWorthIt
        },
    }
}

const fn parse_dismissal(
    raw: crate::proto::InsightDismissal,
) -> Option<database::types::analyses::InsightDismissal> {
    match raw {
        crate::proto::InsightDismissal::Unspecified => None,
        crate::proto::InsightDismissal::Wrong => {
            Some(database::types::analyses::InsightDismissal::Wrong)
        },
        crate::proto::InsightDismissal::Known => {
            Some(database::types::analyses::InsightDismissal::Known)
        },
        crate::proto::InsightDismissal::NotWorthIt => {
            Some(database::types::analyses::InsightDismissal::NotWorthIt)
        },
    }
}

const fn proto_better(
    better: database::types::analyses::BetterDirection,
) -> crate::proto::BetterDirection {
    match better {
        database::types::analyses::BetterDirection::Lower => crate::proto::BetterDirection::Lower,
        database::types::analyses::BetterDirection::Higher => crate::proto::BetterDirection::Higher,
    }
}

pub(super) fn proto_proposal(
    proposal: &database::queries::analyses::Proposal,
    points: Option<&serde_json::Value>,
    links: &[database::queries::reviews::FeedLink],
) -> crate::proto::ProposedProbe {
    let threshold = proposal.threshold_comparator.zip(proposal.threshold_value);
    let feed = links.iter().find(|link| link.feed.id == proposal.feed_id);
    let tried_for = time::Duration::seconds(features::signals::BACKTEST_SECONDS.into());
    let window = proposal.created_at - tried_for..proposal.created_at;
    crate::proto::ProposedProbe {
        public_id: proposal.public_id.to_string(),
        name: proposal.name.as_str().to_owned(),
        kind: crate::grpc::observability::proto_probe_kind(proposal.kind),
        query: proposal.query.as_str().to_owned(),
        threshold: threshold.map(|(comparator, value)| crate::proto::ProbeThreshold {
            comparator: crate::grpc::observability::proto_comparator(comparator),
            value,
        }),
        window_seconds: crate::grpc::analyses::unsigned(proposal.window_seconds.get()),
        severity: crate::grpc::observability::proto_severity(proposal.severity),
        rationale: proposal.rationale.as_str().to_owned(),
        points_evaluated: crate::grpc::analyses::unsigned(*proposal.points_evaluated),
        points_fired: crate::grpc::analyses::unsigned(*proposal.points_fired),
        created_at: Some(crate::grpc::timestamp(proposal.created_at)),
        state: proto_proposal_state(proposal.state()).into(),
        reject_reason: proposal.reject_reason.as_ref().map(|reason| reason.as_str().to_owned()),
        decided_at: proposal.decided_at.map(crate::grpc::timestamp),
        points: points.map_or_default(proto_points),
        feed_name: feed
            .map(|link| format!("{} / {}", link.source_name.as_str(), link.feed.name.as_str())),
        explore_url: features::analyses::review::explore_url(
            links,
            Some(proposal.feed_id),
            proposal.query.as_str(),
            window,
        ),
    }
}

fn proto_evidence(
    cited: &database::queries::analyses::Evidence,
    points: Option<&serde_json::Value>,
    links: &[database::queries::reviews::FeedLink],
) -> crate::proto::AnalystEvidence {
    crate::proto::AnalystEvidence {
        result_id: cited.result_id.to_string(),
        kind: crate::grpc::observability::proto_probe_kind(cited.kind),
        query: cited.query.as_str().to_owned(),
        window_start: Some(crate::grpc::timestamp(cited.window_start)),
        window_end: Some(crate::grpc::timestamp(cited.window_end)),
        measure: cited.measure.label().to_owned(),
        series: cited.series.as_ref().map(|series| series.as_str().to_owned()),
        cited_value: cited.cited_value,
        observed_value: cited.observed_value,
        points: points.map_or_default(proto_points),
        explore_url: cited.scoped_query.as_ref().and_then(|query| {
            features::analyses::review::explore_url(
                links,
                cited.feed_id,
                query.as_str(),
                cited.window_start..cited.window_end,
            )
        }),
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Around<'a> {
    pub(super) points: &'a [Option<serde_json::Value>],
    pub(super) links: &'a [database::queries::reviews::FeedLink],
    pub(super) harness: Option<&'a database::types::analyses::AnalysisHarness>,
    pub(super) model: Option<&'a database::types::analyses::AnalysisModel>,
    pub(super) similar_dismissed: u32,
}

pub(super) fn proto_insight(
    cited: &database::queries::analyses::CitedInsight,
    around: Around<'_>,
) -> crate::proto::AnalystInsight {
    let database::queries::analyses::CitedInsight { insight, evidence, database_evidence } = cited;
    let Around { points, links, harness, model, similar_dismissed } = around;
    crate::proto::AnalystInsight {
        public_id: insight.public_id.to_string(),
        severity: crate::grpc::observability::proto_severity(insight.severity),
        title: insight.title.as_str().to_owned(),
        summary: insight.summary.as_str().to_owned(),
        action: insight.action.as_str().to_owned(),
        evidence: evidence
            .iter()
            .enumerate()
            .map(|(index, cited)| {
                proto_evidence(cited, points.get(index).and_then(Option::as_ref), links)
            })
            .collect(),
        created_at: Some(crate::grpc::timestamp(insight.created_at)),
        database_evidence: database_evidence
            .iter()
            .map(|cited| crate::proto::AnalystDatabaseEvidence {
                result_id: cited.result_id.to_string(),
                saved_query: cited.saved_query.as_ref().map(|name| name.as_str().to_owned()),
                query: cited.query.as_str().to_owned(),
                asked_at: Some(crate::grpc::timestamp(cited.asked_at)),
                column: cited.column_name.as_ref().map(|name| name.as_str().to_owned()),
                cited_value: cited.cited_value,
                observed_value: cited.observed_value,
            })
            .collect(),
        importance: insight.importance.as_ref().map(|text| text.as_str().to_owned()),
        confidence: insight
            .confidence
            .map_or(crate::proto::SuggestionLevel::Unspecified, proto_level)
            .into(),
        state: proto_insight_state(insight.state()).into(),
        dismissal: insight
            .dismissal
            .map_or(crate::proto::InsightDismissal::Unspecified, proto_dismissal)
            .into(),
        dismiss_note: insight.dismiss_note.as_ref().map(|note| note.as_str().to_owned()),
        dismissed_at: insight.dismissed_at.map(crate::grpc::timestamp),
        issue_number: insight.issue_number.map(|number| crate::grpc::analyses::unsigned(*number)),
        issue_url: insight.issue_url.as_ref().map(|url| url.as_str().to_owned()),
        filed_at: insight.filed_at.map(crate::grpc::timestamp),
        issue_closed_at: insight.issue_closed_at.map(crate::grpc::timestamp),
        measure_after: insight.measure_after.map(crate::grpc::timestamp),
        harness: harness.map(|harness| harness.as_str().to_owned()),
        model: model.map(|model| model.as_str().to_owned()),
        similar_dismissed,
    }
}

fn index(position: database::types::NonNegativeSmallint) -> u32 {
    crate::grpc::analyses::unsigned((*position).into())
}

fn proto_option(
    detail: &database::queries::reviews::Detail,
    position: usize,
) -> crate::proto::SuggestionOption {
    let option = &detail.options[position];
    let draft = features::analyses::issue::draft(detail, Some(position));
    crate::proto::SuggestionOption {
        title: option.title.as_str().to_owned(),
        summary: option.summary.as_str().to_owned(),
        impact: option.impact.as_str().to_owned(),
        scope: option.scope.as_str().to_owned(),
        risk: option.risk.as_str().to_owned(),
        risk_level: proto_level(option.risk_level).into(),
        issue_title: draft.title,
        issue_body: draft.body,
    }
}

fn proto_measurement(
    detail: &database::queries::reviews::Detail,
) -> Option<crate::proto::InsightMeasurement> {
    let insight = detail.insight();
    let (position, better) = insight.tracked_position.zip(insight.tracked_better)?;
    Some(crate::proto::InsightMeasurement {
        evidence: index(position),
        better: proto_better(better).into(),
        value: insight.outcome_value,
        window_start: insight.outcome_window_start.map(crate::grpc::timestamp),
        window_end: insight.outcome_window_end.map(crate::grpc::timestamp),
        measured_at: insight.measured_at.map(crate::grpc::timestamp),
        points: detail.outcome_points_json.as_ref().map_or_default(proto_points),
    })
}

pub(super) struct Shown<'a> {
    pub(super) detail: &'a database::queries::reviews::Detail,
    pub(super) similar_dismissed: u32,
    pub(super) links: &'a [database::queries::reviews::FeedLink],
    pub(super) at: time::OffsetDateTime,
    pub(super) base_url: Option<&'a str>,
    pub(super) can_file: bool,
}

pub(super) fn proto_detail(shown: &Shown<'_>) -> crate::proto::GetAnalystInsightResponse {
    let Shown { detail, similar_dismissed, links, at, base_url, can_file } = *shown;
    let insight = detail.insight();
    let repository = &detail.repository;
    let is_open = insight.state() == database::queries::analyses::InsightState::Open;
    let bare = detail
        .options
        .is_empty()
        .then(|| features::analyses::issue::draft(detail, None))
        .map(|draft| (draft.title, draft.body))
        .unzip();
    let around = Around {
        points: &detail.evidence_points,
        links,
        harness: detail.author.harness.as_ref(),
        model: detail.author.model.as_ref(),
        similar_dismissed,
    };
    crate::proto::GetAnalystInsightResponse {
        insight: Some(proto_insight(&detail.cited, around)),
        project_slug: repository.slug.as_str().to_owned(),
        options: (0..detail.options.len()).map(|position| proto_option(detail, position)).collect(),
        recommended_option: insight.recommended_position.map(index),
        chosen_option: insight.chosen_position.map(index),
        issue_title: bare.0,
        issue_body: bare.1,
        issue_footer: features::analyses::issue::footer(
            insight.public_id,
            &repository.slug,
            base_url,
        ),
        repository: format!(
            "{}/{}",
            repository.github_owner.as_str(),
            repository.github_repo.as_str()
        ),
        is_public: features::analyses::issue::is_public(detail),
        can_file: can_file && is_open,
        being_filed: is_open && insight.handoff_until.is_some_and(|until| until > at),
        filing_was_interrupted: is_open && insight.handoff_until.is_some_and(|until| until <= at),
        measurement: proto_measurement(detail),
    }
}

pub(super) fn parse_edited(
    query: &str,
    threshold: Option<crate::grpc::whole::public::ProbeThreshold>,
    window_seconds: u32,
) -> Result<features::analyses::review::Edited, tonic::Status> {
    let query = database::types::observability::ObservabilityProbeQuery::parse_trimmed(query)
        .map_err(|error| crate::grpc::analyses::invalid("query", error))?;
    Ok(features::analyses::review::Edited {
        query,
        threshold: crate::grpc::observability::parse_threshold(threshold)?,
        window_seconds: crate::grpc::observability::parse_window_seconds(window_seconds)?,
    })
}

fn proposal_not_found() -> tonic::Status {
    tonic::Status::not_found("proposed probe not found")
}

fn already_decided(state: database::queries::analyses::ProposalState) -> tonic::Status {
    let state = match state {
        database::queries::analyses::ProposalState::Open => "open",
        database::queries::analyses::ProposalState::Accepted => "accepted",
        database::queries::analyses::ProposalState::Rejected => "rejected",
    };
    tonic::Status::failed_precondition(format!("this probe is already {state}"))
}

fn refused(refusal: &features::signals::Refusal) -> tonic::Status {
    if refusal.may_pass() {
        tonic::Status::aborted(format!("{refusal}. Try it again in a moment."))
    } else {
        crate::grpc::analyses::invalid("query", refusal)
    }
}

pub(super) fn tried(
    outcome: features::analyses::review::TryOutcome,
) -> Result<crate::proto::TryProbeResponse, tonic::Status> {
    match outcome {
        features::analyses::review::TryOutcome::Tried(tried) => {
            Ok(crate::proto::TryProbeResponse {
                points_evaluated: tried.points_evaluated,
                points_fired: tried.points_fired,
                points: tried
                    .points
                    .into_iter()
                    .map(|(unix_seconds, value)| crate::proto::ChartPoint { unix_seconds, value })
                    .collect(),
            })
        },
        features::analyses::review::TryOutcome::NotFound => Err(proposal_not_found()),
        features::analyses::review::TryOutcome::Decided(state) => Err(already_decided(state)),
        features::analyses::review::TryOutcome::Invalid(error) => {
            Err(crate::grpc::analyses::invalid("probe", error))
        },
        features::analyses::review::TryOutcome::Refused(refusal) => Err(refused(&refusal)),
    }
}

fn too_many_probes() -> tonic::Status {
    tonic::Status::resource_exhausted(format!(
        "the project already has {} probes",
        database::types::observability::PROJECT_PROBES_MAX
    ))
}

fn name_taken() -> tonic::Status {
    tonic::Status::already_exists("the project already has a probe with that name")
}

pub(super) fn accept_error(error: &database::Error) -> tonic::Status {
    if database::queries::observability::is_probe_name_conflict(error) {
        name_taken()
    } else if database::queries::observability::is_probe_limit_exceeded(error) {
        too_many_probes()
    } else {
        crate::grpc::database_status(error)
    }
}

pub(super) fn accepted(
    outcome: features::analyses::review::AcceptOutcome,
) -> Result<crate::proto::AcceptProbeResponse, tonic::Status> {
    match outcome {
        features::analyses::review::AcceptOutcome::Accepted(saved) => {
            Ok(crate::proto::AcceptProbeResponse {
                probe_public_id: saved.probe.public_id.to_string(),
                probe_name: saved.probe.name.as_str().to_owned(),
            })
        },
        features::analyses::review::AcceptOutcome::NotFound => Err(proposal_not_found()),
        features::analyses::review::AcceptOutcome::Decided(state) => Err(already_decided(state)),
        features::analyses::review::AcceptOutcome::NameTaken => Err(name_taken()),
        features::analyses::review::AcceptOutcome::TooManyProbes => Err(too_many_probes()),
        features::analyses::review::AcceptOutcome::UnusableFeed(unusable) => {
            Err(tonic::Status::failed_precondition(unusable.to_string()))
        },
        features::analyses::review::AcceptOutcome::Invalid(error) => {
            Err(crate::grpc::analyses::invalid("query", error))
        },
        features::analyses::review::AcceptOutcome::Refused(refusal) => Err(refused(&refusal)),
    }
}

pub(super) fn rejected(
    outcome: features::analyses::review::RejectOutcome,
) -> Result<crate::proto::RejectProbeResponse, tonic::Status> {
    match outcome {
        features::analyses::review::RejectOutcome::Rejected => {
            Ok(crate::proto::RejectProbeResponse {})
        },
        features::analyses::review::RejectOutcome::NotFound => Err(proposal_not_found()),
        features::analyses::review::RejectOutcome::Decided(state) => Err(already_decided(state)),
    }
}

pub(super) fn insight_not_found() -> tonic::Status {
    tonic::Status::not_found("insight not found")
}

fn not_open(state: database::queries::analyses::InsightState) -> tonic::Status {
    let state = match state {
        database::queries::analyses::InsightState::Open => "open",
        database::queries::analyses::InsightState::Dismissed => "dismissed",
        database::queries::analyses::InsightState::Filed
        | database::queries::analyses::InsightState::Measuring
        | database::queries::analyses::InsightState::Closed
        | database::queries::analyses::InsightState::Measured(_) => "a GitHub issue",
    };
    tonic::Status::failed_precondition(format!("this insight is already {state}"))
}

fn being_filed() -> tonic::Status {
    tonic::Status::failed_precondition("someone is filing this insight now")
}

pub(super) fn filed(
    outcome: features::analyses::review::FileOutcome,
) -> Result<crate::proto::FileAnalystInsightResponse, tonic::Status> {
    match outcome {
        features::analyses::review::FileOutcome::Filed { issue_number, issue_url } => {
            Ok(crate::proto::FileAnalystInsightResponse {
                issue_number: crate::grpc::analyses::unsigned(*issue_number),
                issue_url,
            })
        },
        features::analyses::review::FileOutcome::FiledButNotRecorded { issue_url } => {
            Err(tonic::Status::aborted(format!(
                "GitHub has the issue, but garimpo couldn't record it: {issue_url}. \
                 Close it before you file this insight again."
            )))
        },
        features::analyses::review::FileOutcome::NotFound => Err(insight_not_found()),
        features::analyses::review::FileOutcome::NoSuchOption => {
            Err(crate::grpc::analyses::invalid("option", "pick an option of this insight"))
        },
        features::analyses::review::FileOutcome::NotOpen(state) => Err(not_open(state)),
        features::analyses::review::FileOutcome::BeingFiled => Err(being_filed()),
        features::analyses::review::FileOutcome::GithubNotConfigured => {
            Err(tonic::Status::failed_precondition("garimpo needs its GitHub App to file an issue"))
        },
        features::analyses::review::FileOutcome::GithubRefused(message) => {
            Err(tonic::Status::aborted(format!("GitHub filed no issue: {message}")))
        },
        features::analyses::review::FileOutcome::GithubUnconfirmed(message) => {
            Err(tonic::Status::aborted(format!(
                "GitHub didn't confirm the issue: {message}. \
                 Look for it in the repository before you file it again."
            )))
        },
    }
}

pub(super) fn parse_dismiss(
    raw: crate::proto::InsightDismissal,
    note: Option<&str>,
) -> Result<
    (database::types::analyses::InsightDismissal, Option<database::types::analyses::AnalystProse>),
    tonic::Status,
> {
    let dismissal = parse_dismissal(raw)
        .ok_or_else(|| crate::grpc::analyses::invalid("dismissal", "say why"))?;
    let note = note
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .map(|note| prose("note", note))
        .transpose()?;
    Ok((dismissal, note))
}

pub(super) fn prose(
    field: &'static str,
    text: &str,
) -> Result<database::types::analyses::AnalystProse, tonic::Status> {
    text.trim().replace("\r\n", "\n").try_into().map_err(
        |error: database::types::DomainTextError| crate::grpc::analyses::invalid(field, error),
    )
}

pub(super) fn dismissed(
    outcome: database::queries::reviews::DismissOutcome,
) -> Result<crate::proto::DismissAnalystInsightResponse, tonic::Status> {
    match outcome {
        database::queries::reviews::DismissOutcome::Dismissed => {
            Ok(crate::proto::DismissAnalystInsightResponse {})
        },
        database::queries::reviews::DismissOutcome::NotFound => Err(insight_not_found()),
        database::queries::reviews::DismissOutcome::NotOpen(state) => Err(not_open(state)),
        database::queries::reviews::DismissOutcome::BeingFiled => Err(being_filed()),
    }
}
