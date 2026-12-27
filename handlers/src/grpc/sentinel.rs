pub(crate) struct Sentinel {
    pub(crate) state: crate::state::AppState,
}

fn proto_timestamp(at: time::OffsetDateTime) -> prost_types::Timestamp {
    let nanos = i32::try_from(at.nanosecond())
        .unwrap_or_else(|_| unreachable!("nanosecond is strictly below 1_000_000_000"));
    prost_types::Timestamp { seconds: at.unix_timestamp(), nanos }
}

fn proto_probe_kind(kind: database::types::sentinel::SentinelProbeKind) -> i32 {
    match kind {
        database::types::sentinel::SentinelProbeKind::Metric => {
            crate::proto::SentinelProbeKind::Metric.into()
        },
        database::types::sentinel::SentinelProbeKind::Logs => {
            crate::proto::SentinelProbeKind::Logs.into()
        },
        database::types::sentinel::SentinelProbeKind::Alert => {
            crate::proto::SentinelProbeKind::Alert.into()
        },
        database::types::sentinel::SentinelProbeKind::Failures => {
            crate::proto::SentinelProbeKind::Failures.into()
        },
        database::types::sentinel::SentinelProbeKind::Mutants => {
            crate::proto::SentinelProbeKind::Mutants.into()
        },
        database::types::sentinel::SentinelProbeKind::Crash => {
            crate::proto::SentinelProbeKind::Crash.into()
        },
        database::types::sentinel::SentinelProbeKind::Traces => {
            crate::proto::SentinelProbeKind::Traces.into()
        },
        database::types::sentinel::SentinelProbeKind::Flaky => {
            crate::proto::SentinelProbeKind::Flaky.into()
        },
        database::types::sentinel::SentinelProbeKind::Digest => {
            crate::proto::SentinelProbeKind::Digest.into()
        },
    }
}

fn proto_severity(severity: database::types::sentinel::SentinelSeverity) -> i32 {
    match severity {
        database::types::sentinel::SentinelSeverity::Info => {
            crate::proto::SentinelSeverity::Info.into()
        },
        database::types::sentinel::SentinelSeverity::Warning => {
            crate::proto::SentinelSeverity::Warning.into()
        },
        database::types::sentinel::SentinelSeverity::Critical => {
            crate::proto::SentinelSeverity::Critical.into()
        },
    }
}

fn proto_finding_state(state: database::types::sentinel::SentinelFindingState) -> i32 {
    match state {
        database::types::sentinel::SentinelFindingState::Held => {
            crate::proto::SentinelFindingState::Held.into()
        },
        database::types::sentinel::SentinelFindingState::Open => {
            crate::proto::SentinelFindingState::Open.into()
        },
        database::types::sentinel::SentinelFindingState::Quiet => {
            crate::proto::SentinelFindingState::Quiet.into()
        },
        database::types::sentinel::SentinelFindingState::ClosedCompleted => {
            crate::proto::SentinelFindingState::ClosedCompleted.into()
        },
        database::types::sentinel::SentinelFindingState::ClosedNotPlanned => {
            crate::proto::SentinelFindingState::ClosedNotPlanned.into()
        },
        database::types::sentinel::SentinelFindingState::Muted => {
            crate::proto::SentinelFindingState::Muted.into()
        },
    }
}

fn proto_action_kind(kind: database::types::sentinel::SentinelActionKind) -> i32 {
    match kind {
        database::types::sentinel::SentinelActionKind::Open => {
            crate::proto::SentinelActionKind::Open.into()
        },
        database::types::sentinel::SentinelActionKind::Comment => {
            crate::proto::SentinelActionKind::Comment.into()
        },
        database::types::sentinel::SentinelActionKind::Reopen => {
            crate::proto::SentinelActionKind::Reopen.into()
        },
        database::types::sentinel::SentinelActionKind::Quiet => {
            crate::proto::SentinelActionKind::Quiet.into()
        },
        database::types::sentinel::SentinelActionKind::Keep => {
            crate::proto::SentinelActionKind::Keep.into()
        },
        database::types::sentinel::SentinelActionKind::Hold => {
            crate::proto::SentinelActionKind::Hold.into()
        },
        database::types::sentinel::SentinelActionKind::FileIssue => {
            crate::proto::SentinelActionKind::FileIssue.into()
        },
        database::types::sentinel::SentinelActionKind::Mute => {
            crate::proto::SentinelActionKind::Mute.into()
        },
        database::types::sentinel::SentinelActionKind::Unmute => {
            crate::proto::SentinelActionKind::Unmute.into()
        },
        database::types::sentinel::SentinelActionKind::Snooze => {
            crate::proto::SentinelActionKind::Snooze.into()
        },
    }
}

fn proto_action_status(status: database::types::sentinel::SentinelActionStatus) -> i32 {
    match status {
        database::types::sentinel::SentinelActionStatus::Recorded => {
            crate::proto::SentinelActionStatus::Recorded.into()
        },
        database::types::sentinel::SentinelActionStatus::Enqueued => {
            crate::proto::SentinelActionStatus::Enqueued.into()
        },
        database::types::sentinel::SentinelActionStatus::Succeeded => {
            crate::proto::SentinelActionStatus::Succeeded.into()
        },
        database::types::sentinel::SentinelActionStatus::Failed => {
            crate::proto::SentinelActionStatus::Failed.into()
        },
        database::types::sentinel::SentinelActionStatus::Suggested => {
            crate::proto::SentinelActionStatus::Suggested.into()
        },
        database::types::sentinel::SentinelActionStatus::Withdrawn => {
            crate::proto::SentinelActionStatus::Withdrawn.into()
        },
    }
}

fn parse_state_choice(
    choice: &crate::grpc::whole::public::SentinelFindingStateChoice,
) -> database::types::sentinel::SentinelFindingState {
    match choice.state {
        crate::grpc::whole::public::sentinel_finding_state_choice::State::Held(()) => {
            database::types::sentinel::SentinelFindingState::Held
        },
        crate::grpc::whole::public::sentinel_finding_state_choice::State::Open(()) => {
            database::types::sentinel::SentinelFindingState::Open
        },
        crate::grpc::whole::public::sentinel_finding_state_choice::State::Quiet(()) => {
            database::types::sentinel::SentinelFindingState::Quiet
        },
        crate::grpc::whole::public::sentinel_finding_state_choice::State::ClosedCompleted(()) => {
            database::types::sentinel::SentinelFindingState::ClosedCompleted
        },
        crate::grpc::whole::public::sentinel_finding_state_choice::State::ClosedNotPlanned(()) => {
            database::types::sentinel::SentinelFindingState::ClosedNotPlanned
        },
        crate::grpc::whole::public::sentinel_finding_state_choice::State::Muted(()) => {
            database::types::sentinel::SentinelFindingState::Muted
        },
    }
}

fn parse_severity_choice(
    choice: &crate::grpc::whole::public::SentinelSeverityChoice,
) -> database::types::sentinel::SentinelSeverity {
    match choice.severity {
        crate::grpc::whole::public::sentinel_severity_choice::Severity::Info(()) => {
            database::types::sentinel::SentinelSeverity::Info
        },
        crate::grpc::whole::public::sentinel_severity_choice::Severity::Warning(()) => {
            database::types::sentinel::SentinelSeverity::Warning
        },
        crate::grpc::whole::public::sentinel_severity_choice::Severity::Critical(()) => {
            database::types::sentinel::SentinelSeverity::Critical
        },
    }
}

fn proto_finding(
    finding: &database::queries::sentinel::SentinelFinding,
    grafana_url: Option<&sentinel::config::GrafanaUrl>,
) -> crate::proto::SentinelFinding {
    let links = features::sentinel::explore_links_for_finding(finding, grafana_url)
        .into_iter()
        .map(|link| crate::proto::SentinelLink { label: link.label, url: link.url })
        .collect();
    let issue_number = finding
        .issue_number
        .map(|number| u64::try_from(*number).unwrap_or_else(|_| unreachable!("positive i64")));
    let absent_sweeps =
        u32::try_from(*finding.absent_sweeps).unwrap_or_else(|_| unreachable!("non-negative i32"));
    crate::proto::SentinelFinding {
        fingerprint: finding.fingerprint.as_str().to_owned(),
        probe: finding.probe.as_str().to_owned(),
        kind: proto_probe_kind(finding.kind),
        subject: finding.subject.as_str().to_owned(),
        severity: proto_severity(finding.severity),
        title: features::sentinel::title_of(finding),
        state: proto_finding_state(finding.state),
        issue_repo: finding.issue_repo.as_ref().map(|repo| repo.as_str().to_owned()),
        issue_number,
        issue_url: finding.issue_url.as_ref().map(|url| (**url).to_owned()),
        hold_reason: finding.hold_reason.as_ref().map(|text| (**text).to_owned()),
        mute_reason: finding.mute_reason.as_ref().map(|text| (**text).to_owned()),
        runbook: finding.runbook.as_ref().map(|text| (**text).to_owned()),
        evidence_json: finding.evidence_json.to_string(),
        links,
        first_seen: Some(proto_timestamp(finding.first_seen)),
        last_seen: Some(proto_timestamp(finding.last_seen)),
        absent_sweeps,
        quiet_notified_at: finding.quiet_notified_at.map(proto_timestamp),
        updated_at: Some(proto_timestamp(finding.updated_at)),
        snoozed_until: finding.snoozed_until.map(proto_timestamp),
        suggested: None,
        grade: None,
    }
}

fn proto_suggestion(
    suggestion: features::sentinel::suggestions::Suggestion,
) -> crate::proto::SentinelSuggestion {
    let features::sentinel::suggestions::Suggestion { action, write } = suggestion;
    let digest = write.digest().to_string();
    let (repo, issue_number) = write.target();
    let repo = repo.to_owned();
    let (title, body, labels, closes_issue) = match write.write {
        features::sentinel::SentinelWritePayload::Open { title, body, labels, .. } => {
            (Some(title), body, labels, false)
        },
        features::sentinel::SentinelWritePayload::Comment { body, .. }
        | features::sentinel::SentinelWritePayload::Reopen { body, .. } => {
            (None, body, Vec::new(), false)
        },
        features::sentinel::SentinelWritePayload::Quiet { body, close, .. } => {
            (None, body, Vec::new(), close)
        },
    };
    crate::proto::SentinelSuggestion {
        id: *action.id,
        kind: proto_action_kind(action.kind),
        created_at: Some(proto_timestamp(action.created_at)),
        repo,
        issue_number,
        title,
        body,
        labels,
        closes_issue,
        digest,
    }
}

fn proto_sighting(
    sighting: &database::queries::sentinel::SentinelSighting,
) -> crate::proto::SentinelSighting {
    crate::proto::SentinelSighting {
        id: *sighting.id,
        fingerprint: sighting.fingerprint.as_str().to_owned(),
        seen_at: Some(proto_timestamp(sighting.seen_at)),
        severity: proto_severity(sighting.severity),
        title: sighting.title.as_str().to_owned(),
        evidence_json: sighting.evidence_json.to_string(),
    }
}

fn proto_action(
    action: &database::queries::sentinel::SentinelAction,
) -> crate::proto::SentinelAction {
    let issue_number = action
        .issue_number
        .map(|number| u64::try_from(*number).unwrap_or_else(|_| unreachable!("positive i64")));
    crate::proto::SentinelAction {
        id: *action.id,
        fingerprint: action.fingerprint.as_str().to_owned(),
        kind: proto_action_kind(action.kind),
        status: proto_action_status(action.status),
        reason: action.reason.as_ref().map(|text| (**text).to_owned()),
        issue_repo: action.issue_repo.as_ref().map(|repo| repo.as_str().to_owned()),
        issue_number,
        issue_url: action.issue_url.as_ref().map(|url| (**url).to_owned()),
        error_message: action.error_message.as_ref().map(|text| (**text).to_owned()),
        created_at: Some(proto_timestamp(action.created_at)),
        completed_at: action.completed_at.map(proto_timestamp),
    }
}

fn parse_fingerprint(
    raw: String,
) -> Result<database::types::sentinel::SentinelFingerprint, tonic::Status> {
    database::types::sentinel::SentinelFingerprint::parse(raw)
        .map_err(|error| tonic::Status::invalid_argument(format!("fingerprint: {error}")))
}

fn parse_page_token(
    token: &str,
) -> Result<database::queries::sentinel::FindingsCursor, tonic::Status> {
    let invalid = || tonic::Status::invalid_argument("invalid findings page token");
    if token.len() > 20 + 1 + database::types::sentinel::FINGERPRINT_HEX_LEN {
        return Err(invalid());
    }
    let (micros, fingerprint) = token.split_once(':').ok_or_else(invalid)?;
    let micros = micros.parse::<i64>().map_err(|_| invalid())?;
    let last_seen = time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(micros) * 1000)
        .map_err(|_| invalid())?;
    Ok(database::queries::sentinel::FindingsCursor {
        last_seen,
        fingerprint: parse_fingerprint(fingerprint.to_owned())?,
    })
}

fn parse_limit(raw: Option<u32>) -> Result<std::num::NonZeroU16, tonic::Status> {
    let value = match raw {
        None => features::sentinel::LIST_LIMIT_DEFAULT,
        Some(0) => {
            return Err(tonic::Status::invalid_argument("limit: must be at least 1"));
        },
        Some(limit) => {
            let max = u32::from(features::sentinel::LIST_LIMIT_MAX);
            if limit > max {
                return Err(tonic::Status::invalid_argument(format!(
                    "limit: must be at most {max}"
                )));
            }
            u16::try_from(limit).unwrap_or_else(|_| unreachable!("limit <= LIST_LIMIT_MAX"))
        },
    };
    Ok(std::num::NonZeroU16::new(value)
        .unwrap_or_else(|| unreachable!("limit is verified positive")))
}

fn parse_mute_reason(raw: &str) -> Result<database::types::NonEmptyText, tonic::Status> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > sentinel::config::REASON_MAX_CHARS {
        return Err(tonic::Status::invalid_argument(format!(
            "reason: must be 1..={} characters",
            sentinel::config::REASON_MAX_CHARS
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(tonic::Status::invalid_argument("reason: must not contain control characters"));
    }
    database::types::NonEmptyText::try_from(trimmed.to_owned())
        .map_err(|error| tonic::Status::invalid_argument(format!("reason: {error}")))
}

pub(super) fn not_configured() -> tonic::Status {
    tonic::Status::failed_precondition("sentinel is not configured")
}

pub(super) fn queued(
    outcome: features::sentinel::FileIssueOutcome,
) -> Result<
    (
        Box<database::queries::sentinel::SentinelFinding>,
        database::queries::sentinel::SentinelAction,
    ),
    tonic::Status,
> {
    match outcome {
        features::sentinel::FileIssueOutcome::Queued { finding, action }
        | features::sentinel::FileIssueOutcome::AlreadyQueued { finding, action } => {
            Ok((finding, action))
        },
        features::sentinel::FileIssueOutcome::AlreadyOpen(_) => {
            Err(tonic::Status::already_exists("finding already has an open issue"))
        },
        features::sentinel::FileIssueOutcome::Muted(_) => {
            Err(tonic::Status::failed_precondition("finding is muted"))
        },
        features::sentinel::FileIssueOutcome::Paused => {
            Err(tonic::Status::failed_precondition("sentinel is paused"))
        },
        features::sentinel::FileIssueOutcome::SuggestionChanged(_) => {
            Err(tonic::Status::aborted("the suggestion changed: read it again"))
        },
        features::sentinel::FileIssueOutcome::StartedElsewhere(_) => {
            Err(tonic::Status::failed_precondition(features::inbox::problem::STARTED))
        },
        features::sentinel::FileIssueOutcome::CorruptEvidence(error) => {
            tracing::error!(%error, "stored sentinel evidence could not be decoded");
            Err(tonic::Status::internal("stored finding evidence is invalid"))
        },
        features::sentinel::FileIssueOutcome::NotFound => {
            Err(tonic::Status::not_found("finding not found"))
        },
    }
}

pub(super) fn parse_snooze(hours: u32) -> Result<time::Duration, tonic::Status> {
    let max = features::sentinel::suggestions::SNOOZE_MAX;
    let length = time::Duration::hours(i64::from(hours));
    if !length.is_positive() || length > max {
        return Err(tonic::Status::invalid_argument(format!(
            "hours: must be 1..={}",
            max.whole_hours()
        )));
    }
    Ok(length)
}

fn proto_investigation(
    found: features::sentinel::investigation::Investigation,
) -> crate::proto::SentinelInvestigation {
    let sentinel::render::Investigation { summary, causes, fix } = found.text;
    crate::proto::SentinelInvestigation {
        analysis_id: found.analysis.to_string(),
        finished_at: Some(proto_timestamp(found.finished_at)),
        summary,
        causes: causes
            .into_iter()
            .map(|cause| crate::proto::SentinelCause {
                title: cause.title,
                summary: cause.summary,
                action: cause.action,
                evidence: [cause.evidence, cause.database_evidence].concat(),
            })
            .collect(),
        fix: fix.map(|fix| crate::proto::SentinelFix { title: fix.title, brief: fix.brief }),
    }
}

fn proto_tallies(
    tallies: sentinel::learn::Tallies,
    minutes_to_action: Option<u32>,
) -> crate::proto::SentinelTallies {
    crate::proto::SentinelTallies {
        raised: tallies.raised,
        acted: tallies.acted,
        dismissed: tallies.dismissed,
        ignored: tallies.ignored,
        undecided: tallies.undecided,
        precision: tallies.precision(),
        minutes_to_action,
    }
}

const fn proto_regrades(regrades: sentinel::learn::Regrades) -> crate::proto::SentinelRegrades {
    crate::proto::SentinelRegrades { up: regrades.up, down: regrades.down }
}

const fn proto_opinions(opinions: sentinel::learn::Opinions) -> crate::proto::SentinelOpinions {
    let sentinel::learn::Opinions { useful, not_worth_it, expected, wrong } = opinions;
    crate::proto::SentinelOpinions { useful, not_worth_it, expected, wrong }
}

fn proto_scorecard(scorecard: sentinel::learn::Scorecard) -> crate::proto::SentinelScorecard {
    let sentinel::learn::Fixes { gone, reduced, unchanged, too_early, unknown } = scorecard.fixes;
    crate::proto::SentinelScorecard {
        since: Some(proto_timestamp(scorecard.since)),
        until: Some(proto_timestamp(scorecard.until)),
        total: Some(proto_tallies(scorecard.total, scorecard.minutes_to_action)),
        regrades: Some(proto_regrades(scorecard.regrades)),
        opinions: Some(proto_opinions(scorecard.opinions)),
        fixes: Some(crate::proto::SentinelFixes { gone, reduced, unchanged, too_early, unknown }),
        probes: scorecard
            .probes
            .into_iter()
            .map(|score| crate::proto::SentinelProbeScore {
                probe: score.probe.probe.as_str().to_owned(),
                project: score.probe.project,
                kind: proto_probe_kind(features::sentinel::to_db_kind(score.kind)),
                tallies: Some(proto_tallies(score.tallies, score.minutes_to_action)),
                regrades: Some(proto_regrades(score.regrades)),
                opinions: Some(proto_opinions(score.opinions)),
            })
            .collect(),
    }
}

const fn proto_tally(tally: sentinel::triage::Tally) -> crate::proto::SentinelTally {
    let sentinel::triage::Tally { opened, commented, reopened, quieted, kept, held, waiting } =
        tally;
    crate::proto::SentinelTally { opened, commented, reopened, quieted, kept, held, waiting }
}

const fn proto_decided(decided: features::checks::Decided) -> crate::proto::SentinelDecided {
    match decided {
        features::checks::Decided::Suggested => crate::proto::SentinelDecided::Suggested,
        features::checks::Decided::Started => crate::proto::SentinelDecided::Started,
        features::checks::Decided::Kept => crate::proto::SentinelDecided::Kept,
        features::checks::Decided::Held => crate::proto::SentinelDecided::Held,
    }
}

fn proto_last_sweep(last: features::checks::LastSweep) -> crate::proto::SentinelSweepReport {
    let features::checks::LastSweep { report, titles } = last;
    crate::proto::SentinelSweepReport {
        findings_observed: report.findings_observed,
        probe_failures: report.probe_failures,
        failed_probes: report
            .failed_probes
            .into_iter()
            .map(|failed| crate::proto::SentinelFailedProbe {
                probe: failed.probe,
                error: failed.error,
            })
            .collect(),
        tally: Some(proto_tally(report.tally)),
        steps_total: report.steps_total,
        steps: report
            .steps
            .into_iter()
            .map(|step| crate::proto::SentinelPlanStep {
                title: titles.get(&step.fingerprint).cloned().unwrap_or_default(),
                fingerprint: step.fingerprint,
                decided: proto_decided(step.decided).into(),
                reason: step.reason,
                issue_url: step.issue_url,
            })
            .collect(),
    }
}

fn proto_change_status(status: database::types::sentinel::SentinelChangeStatus) -> i32 {
    match status {
        database::types::sentinel::SentinelChangeStatus::Suggested => {
            crate::proto::SentinelChangeStatus::Suggested.into()
        },
        database::types::sentinel::SentinelChangeStatus::Accepted => {
            crate::proto::SentinelChangeStatus::Accepted.into()
        },
        database::types::sentinel::SentinelChangeStatus::Rejected => {
            crate::proto::SentinelChangeStatus::Rejected.into()
        },
        database::types::sentinel::SentinelChangeStatus::Reverted => {
            crate::proto::SentinelChangeStatus::Reverted.into()
        },
        database::types::sentinel::SentinelChangeStatus::Withdrawn => {
            crate::proto::SentinelChangeStatus::Withdrawn.into()
        },
    }
}

fn proto_change(
    learned: features::sentinel::learning::LearnedChange,
) -> crate::proto::SentinelChange {
    let digest = learned.shown().to_string();
    let features::sentinel::learning::LearnedChange { row, proposal } = learned;
    let fingerprints = match &proposal.change {
        sentinel::learn::Change::MuteFinding { fingerprint }
        | sentinel::learn::Change::RaiseSeverity { fingerprint, .. } => {
            vec![fingerprint.to_string()]
        },
        sentinel::learn::Change::Snooze { fingerprints, .. } => {
            fingerprints.iter().map(ToString::to_string).collect()
        },
        sentinel::learn::Change::MuteProbe { .. }
        | sentinel::learn::Change::CapSeverity { .. }
        | sentinel::learn::Change::Threshold { .. }
        | sentinel::learn::Change::AddTestProbe { .. } => Vec::new(),
    };
    crate::proto::SentinelChange {
        id: *row.id,
        title: proposal.title(),
        status: proto_change_status(row.status),
        evidence: proposal.evidence,
        affected: proposal.affected,
        file_text: proposal.file_text,
        fingerprints,
        digest,
        suggested_at: Some(proto_timestamp(row.suggested_at)),
        decided_at: row.decided_at.map(proto_timestamp),
        reverted_at: row.reverted_at.map(proto_timestamp),
    }
}

fn parse_decision(
    raw: crate::proto::SentinelChangeDecision,
) -> Result<features::sentinel::learning::Decision, tonic::Status> {
    match raw {
        crate::proto::SentinelChangeDecision::Accept => {
            Ok(features::sentinel::learning::Decision::Accept)
        },
        crate::proto::SentinelChangeDecision::Reject => {
            Ok(features::sentinel::learning::Decision::Reject)
        },
        crate::proto::SentinelChangeDecision::Revert => {
            Ok(features::sentinel::learning::Decision::Revert)
        },
        crate::proto::SentinelChangeDecision::Unspecified => {
            Err(tonic::Status::invalid_argument("decision: must be accept, reject or revert"))
        },
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::SentinelService for Sentinel {
    const LIST_FINDINGS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_FINDING_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_FILING_STATUS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const SWEEP_NOW_TRANSACTIONS: database::Budget = database::Budget::of(8);
    const FILE_ISSUE_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const MUTE_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const SNOOZE_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_SENTINEL_STATUS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_LEARNING_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const DECIDE_CHANGE_TRANSACTIONS: database::Budget = database::Budget::of(1);

    async fn list_findings(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListFindingsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListFindingsResponse>, tonic::Status> {
        let request = request.into_inner();
        let filter = database::queries::sentinel::ListFindingsFilter {
            state: request.state.as_ref().map(parse_state_choice),
            min_severity: request.min_severity.as_ref().map(parse_severity_choice),
            suggested_only: request.suggested_only,
            after: request.page_token.as_deref().map(parse_page_token).transpose()?,
        };
        let limit = parse_limit(request.limit)?;
        let features::sentinel::ListFindingsOutcome::Listed(listed) =
            features::sentinel::list_findings(&self.state.database, filter, limit)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        let grafana_url =
            self.state.sentinel_config.as_deref().and_then(|config| config.policy().grafana_url());
        Ok(tonic::Response::new(crate::proto::ListFindingsResponse {
            findings: listed
                .page
                .findings
                .iter()
                .map(|row| crate::proto::SentinelFinding {
                    suggested: listed
                        .waiting
                        .get(&row.fingerprint)
                        .map(|action| proto_action_kind(action.kind)),
                    grade: listed
                        .grades
                        .get(&row.fingerprint)
                        .map(|grade| crate::grpc::inbox::proto_grade(*grade).into()),
                    ..proto_finding(row, grafana_url)
                })
                .collect(),
            next_page_token: listed.page.next.map(|cursor| {
                format!("{}:{}", cursor.last_seen.unix_timestamp_nanos() / 1000, cursor.fingerprint)
            }),
        }))
    }

    async fn get_finding(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetFindingRequest>,
    ) -> Result<tonic::Response<crate::proto::GetFindingResponse>, tonic::Status> {
        let fingerprint = parse_fingerprint(request.into_inner().fingerprint)?;
        let outcome = features::sentinel::get_finding(&self.state.database, fingerprint)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let detail = match outcome {
            features::sentinel::GetFindingOutcome::Found(detail) => detail,
            features::sentinel::GetFindingOutcome::NotFound => {
                return Err(tonic::Status::not_found("finding not found"));
            },
        };
        let grafana_url =
            self.state.sentinel_config.as_deref().and_then(|config| config.policy().grafana_url());
        let features::sentinel::FindingDetail {
            finding,
            suggestion,
            investigation,
            sightings,
            actions,
        } = *detail;
        let suggestion = suggestion.map(proto_suggestion);
        Ok(tonic::Response::new(crate::proto::GetFindingResponse {
            finding: Some(crate::proto::SentinelFinding {
                suggested: suggestion.as_ref().map(|waiting| waiting.kind),
                ..proto_finding(&finding, grafana_url)
            }),
            sightings: sightings.iter().map(proto_sighting).collect(),
            actions: actions.iter().map(proto_action).collect(),
            suggestion,
            investigation: investigation.map(proto_investigation),
        }))
    }

    async fn get_filing_status(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetFilingStatusRequest>,
    ) -> Result<tonic::Response<crate::proto::GetFilingStatusResponse>, tonic::Status> {
        let request = request.into_inner();
        let fingerprint = parse_fingerprint(request.fingerprint)?;
        let requested = request
            .action_id
            .map(database::types::SentinelActionId::try_from)
            .transpose()
            .map_err(|_| tonic::Status::invalid_argument("invalid filing action ID"))?;
        let outcome =
            features::sentinel::filing_status(&self.state.database, fingerprint, requested)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        let status = match outcome {
            features::sentinel::GetFindingOutcome::Found(status) => *status,
            features::sentinel::GetFindingOutcome::NotFound => {
                return Err(tonic::Status::not_found("finding not found"));
            },
        };
        let grafana_url =
            self.state.sentinel_config.as_deref().and_then(|config| config.policy().grafana_url());
        let filing = match status.filing {
            features::sentinel::Filing::Idle => {
                crate::proto::get_filing_status_response::Filing::Idle(())
            },
            features::sentinel::Filing::Queued(id) => {
                crate::proto::get_filing_status_response::Filing::QueuedActionId(*id)
            },
            features::sentinel::Filing::Filed(issue) => {
                crate::proto::get_filing_status_response::Filing::FiledIssue(
                    crate::proto::SentinelLink {
                        label: format!("{}#{}", issue.repo, *issue.number),
                        url: (*issue.url).to_owned(),
                    },
                )
            },
            features::sentinel::Filing::Failed => {
                crate::proto::get_filing_status_response::Filing::Failed(())
            },
        };
        Ok(tonic::Response::new(crate::proto::GetFilingStatusResponse {
            finding: Some(proto_finding(&status.finding, grafana_url)),
            filing: Some(filing),
            suggestion: status.suggestion.map(proto_suggestion),
            investigation: status.investigation.map(proto_investigation),
        }))
    }

    async fn sweep_now(
        &self,
        _request: tonic::Request<crate::grpc::whole::public::SweepNowRequest>,
    ) -> Result<tonic::Response<crate::proto::SweepNowResponse>, tonic::Status> {
        let Some(sweeper) = self.state.sentinel_sweeper.as_ref() else {
            return Err(tonic::Status::failed_precondition("sentinel is not configured"));
        };
        let summary =
            sweeper.sweep_now(&self.state.database).await.map_err(|error| match error {
                features::sentinel::SweepError::AlreadyRunning => {
                    tonic::Status::aborted("a sentinel sweep is already running")
                },
                features::sentinel::SweepError::Paused => {
                    tonic::Status::failed_precondition("sentinel is paused")
                },
                features::sentinel::SweepError::TimedOut => {
                    tonic::Status::deadline_exceeded("sentinel sweep timed out")
                },
                features::sentinel::SweepError::Database(error) => {
                    crate::grpc::database_status(&error)
                },
                features::sentinel::SweepError::Ledger(error) => {
                    tracing::error!(%error, "sentinel sweep failed to read GitHub ledger");
                    tonic::Status::unavailable("sentinel sweep failed to read GitHub ledger")
                },
            })?;
        Ok(tonic::Response::new(crate::proto::SweepNowResponse {
            findings_observed: summary.findings_observed,
            probe_failures: summary.probe_failures,
            tally: Some(proto_tally(summary.tally)),
            actions: summary.actions.iter().map(proto_action).collect(),
        }))
    }

    async fn file_issue(
        &self,
        request: tonic::Request<crate::grpc::whole::public::FileIssueRequest>,
    ) -> Result<tonic::Response<crate::proto::FileIssueResponse>, tonic::Status> {
        let Some(config) = self.state.sentinel_config.as_ref() else {
            return Err(not_configured());
        };
        let request = request.into_inner();
        let fingerprint = parse_fingerprint(request.fingerprint)?;
        let shown = request.suggestion_digest.map(Into::into);
        let outcome = features::sentinel::file_issue(
            &self.state.database,
            std::sync::Arc::clone(config),
            fingerprint,
            features::sentinel::suggestions::FilingRequest::Shown(shown),
            None,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        let grafana_url = config.policy().grafana_url();
        let (finding, action) = queued(outcome)?;
        Ok(tonic::Response::new(crate::proto::FileIssueResponse {
            finding: Some(proto_finding(&finding, grafana_url)),
            action: Some(proto_action(&action)),
        }))
    }

    async fn mute(
        &self,
        request: tonic::Request<crate::grpc::whole::public::MuteRequest>,
    ) -> Result<tonic::Response<crate::proto::MuteResponse>, tonic::Status> {
        let request = request.into_inner();
        let fingerprint = parse_fingerprint(request.fingerprint)?;
        let reason = parse_mute_reason(&request.reason)?;
        let outcome = features::sentinel::mute_finding(&self.state.database, fingerprint, reason)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let grafana_url =
            self.state.sentinel_config.as_deref().and_then(|config| config.policy().grafana_url());
        match outcome {
            features::sentinel::MuteOutcome::Muted { finding, action } => {
                Ok(tonic::Response::new(crate::proto::MuteResponse {
                    finding: Some(proto_finding(&finding, grafana_url)),
                    action: Some(proto_action(&action)),
                }))
            },
            features::sentinel::MuteOutcome::NotFound => {
                Err(tonic::Status::not_found("finding not found"))
            },
        }
    }

    async fn snooze(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SnoozeRequest>,
    ) -> Result<tonic::Response<crate::proto::SnoozeResponse>, tonic::Status> {
        let request = request.into_inner();
        let fingerprint = parse_fingerprint(request.fingerprint)?;
        let length = parse_snooze(request.hours)?;
        let outcome = features::sentinel::suggestions::snooze_finding(
            &self.state.database,
            fingerprint,
            length,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        let grafana_url =
            self.state.sentinel_config.as_deref().and_then(|config| config.policy().grafana_url());
        match outcome {
            features::sentinel::suggestions::SnoozeOutcome::Snoozed { finding, action } => {
                Ok(tonic::Response::new(crate::proto::SnoozeResponse {
                    finding: Some(proto_finding(&finding, grafana_url)),
                    action: Some(proto_action(&action)),
                }))
            },
            features::sentinel::suggestions::SnoozeOutcome::NotFound => {
                Err(tonic::Status::not_found("finding not found"))
            },
        }
    }

    async fn get_sentinel_status(
        &self,
        _request: tonic::Request<crate::grpc::whole::public::GetSentinelStatusRequest>,
    ) -> Result<tonic::Response<crate::proto::GetSentinelStatusResponse>, tonic::Status> {
        let (status, last_sweep) =
            features::sentinel::suggestions::status_and_last_sweep(&self.state.database)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        let pause = status.control.pause().map(|pause| crate::proto::SentinelPause {
            paused_at: Some(proto_timestamp(pause.at)),
            reason: (**pause.reason).to_owned(),
        });
        let budget = self.state.sentinel_config.as_deref().map(|config| {
            let limits = config.policy().limits();
            crate::proto::SentinelBudget {
                suggested_last_hour: status.suggested_last_hour.all,
                max_per_hour: limits.per_hour,
                suggested_last_day: status.suggested_last_day.all,
                max_per_day: limits.per_day,
                critical_last_hour: status.suggested_last_hour.critical,
                critical_last_day: status.suggested_last_day.critical,
            }
        });
        Ok(tonic::Response::new(crate::proto::GetSentinelStatusResponse {
            pause,
            swept_at: status.control.swept_at.map(proto_timestamp),
            waiting: status.waiting,
            budget,
            last_sweep: last_sweep.map(proto_last_sweep),
        }))
    }

    async fn get_learning(
        &self,
        _request: tonic::Request<crate::grpc::whole::public::GetLearningRequest>,
    ) -> Result<tonic::Response<crate::proto::GetLearningResponse>, tonic::Status> {
        let overview = features::sentinel::learning::overview(&self.state.database)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::GetLearningResponse {
            scorecard: overview.scorecard.map(proto_scorecard),
            changes: overview.changes.into_iter().map(proto_change).collect(),
        }))
    }

    async fn decide_change(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DecideChangeRequest>,
    ) -> Result<tonic::Response<crate::proto::DecideChangeResponse>, tonic::Status> {
        let request = request.into_inner();
        let id = database::types::SentinelChangeId::try_from(request.id)
            .map_err(|_| tonic::Status::invalid_argument("id: invalid change ID"))?;
        let decision = parse_decision(request.decision)?;
        let outcome = features::sentinel::learning::decide(
            &self.state.database,
            id,
            decision,
            request.digest.into(),
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::sentinel::learning::DecideOutcome::Decided(change) => {
                Ok(tonic::Response::new(crate::proto::DecideChangeResponse {
                    change: Some(proto_change(*change)),
                }))
            },
            features::sentinel::learning::DecideOutcome::Changed => {
                Err(tonic::Status::aborted("the suggested change is different now: read it again"))
            },
            features::sentinel::learning::DecideOutcome::AlreadyDecided => {
                Err(tonic::Status::failed_precondition("someone already decided on this change"))
            },
            features::sentinel::learning::DecideOutcome::NotFound => {
                Err(tonic::Status::not_found("change not found"))
            },
        }
    }
}
