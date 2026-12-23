pub(crate) struct Loops {
    pub(crate) state: crate::state::AppState,
}

const fn proto_cadence(cadence: database::types::loops::LoopCadence) -> crate::proto::LoopCadence {
    match cadence {
        database::types::loops::LoopCadence::Manual => crate::proto::LoopCadence::Manual,
        database::types::loops::LoopCadence::Daily => crate::proto::LoopCadence::Daily,
        database::types::loops::LoopCadence::Weekly => crate::proto::LoopCadence::Weekly,
    }
}

const fn proto_read(read: database::types::loops::LoopRead) -> crate::proto::LoopRead {
    match read {
        database::types::loops::LoopRead::Runs => crate::proto::LoopRead::Runs,
        database::types::loops::LoopRead::JobLogs => crate::proto::LoopRead::JobLogs,
        database::types::loops::LoopRead::Tests => crate::proto::LoopRead::Tests,
        database::types::loops::LoopRead::Signals => crate::proto::LoopRead::Signals,
        database::types::loops::LoopRead::Insights => crate::proto::LoopRead::Insights,
    }
}

const fn proto_context_kind(
    kind: database::types::loops::ContextKind,
) -> crate::proto::ContextKind {
    match kind {
        database::types::loops::ContextKind::Link => crate::proto::ContextKind::Link,
        database::types::loops::ContextKind::Note => crate::proto::ContextKind::Note,
        database::types::loops::ContextKind::Instruction => crate::proto::ContextKind::Instruction,
    }
}

const fn proto_state(
    state: database::types::loops::SuggestionState,
) -> crate::proto::SuggestionState {
    match state {
        database::types::loops::SuggestionState::New => crate::proto::SuggestionState::New,
        database::types::loops::SuggestionState::Started => crate::proto::SuggestionState::Started,
        database::types::loops::SuggestionState::InProgress => {
            crate::proto::SuggestionState::InProgress
        },
        database::types::loops::SuggestionState::ReadyForReview => {
            crate::proto::SuggestionState::ReadyForReview
        },
        database::types::loops::SuggestionState::Merged => crate::proto::SuggestionState::Merged,
        database::types::loops::SuggestionState::Closed => crate::proto::SuggestionState::Closed,
        database::types::loops::SuggestionState::Reflected => {
            crate::proto::SuggestionState::Reflected
        },
        database::types::loops::SuggestionState::Dismissed => {
            crate::proto::SuggestionState::Dismissed
        },
    }
}

const fn proto_level(
    level: database::types::loops::SuggestionLevel,
) -> crate::proto::SuggestionLevel {
    match level {
        database::types::loops::SuggestionLevel::Low => crate::proto::SuggestionLevel::Low,
        database::types::loops::SuggestionLevel::Medium => crate::proto::SuggestionLevel::Medium,
        database::types::loops::SuggestionLevel::High => crate::proto::SuggestionLevel::High,
    }
}

const fn proto_outcome(
    outcome: database::types::loops::SuggestionOutcome,
) -> crate::proto::SuggestionOutcome {
    match outcome {
        database::types::loops::SuggestionOutcome::Worked => {
            crate::proto::SuggestionOutcome::Worked
        },
        database::types::loops::SuggestionOutcome::DidNotWork => {
            crate::proto::SuggestionOutcome::DidNotWork
        },
        database::types::loops::SuggestionOutcome::Unclear => {
            crate::proto::SuggestionOutcome::Unclear
        },
    }
}

const fn proto_spent(spent: Option<features::loops::Spent>) -> crate::proto::LoopSpentBudget {
    match spent {
        Some(features::loops::Spent::Runs) => crate::proto::LoopSpentBudget::Runs,
        Some(features::loops::Spent::Tokens) => crate::proto::LoopSpentBudget::Tokens,
        None | Some(features::loops::Spent::Analyses(_)) => {
            crate::proto::LoopSpentBudget::Unspecified
        },
    }
}

fn positive(number: database::types::PositiveInteger) -> u32 {
    crate::grpc::analyses::unsigned(*number)
}

fn index(position: database::types::NonNegativeSmallint) -> u32 {
    crate::grpc::analyses::unsigned((*position).into())
}

fn proto_context(item: database::queries::loops::ContextItem) -> crate::proto::ContextItem {
    crate::proto::ContextItem {
        public_id: item.public_id.to_string(),
        kind: proto_context_kind(item.kind).into(),
        title: item.title.into_string(),
        url: item.url.map(database::types::loops::ContextUrl::into_string),
        body: item.body.map(database::types::loops::LoopText::into_string),
    }
}

fn proto_run(
    run: &database::queries::analyses::Analysis,
    rejections: &[database::queries::analyses::Rejection],
) -> crate::proto::LoopRun {
    crate::proto::LoopRun {
        public_id: run.public_id.to_string(),
        trigger: crate::grpc::analyses::proto_trigger(run.trigger).into(),
        state: crate::grpc::analyses::proto_state(run.state).into(),
        attempts: crate::grpc::analyses::unsigned((*run.attempts).into()),
        model: run.model.as_ref().map(|model| model.as_str().to_owned()),
        input_tokens: crate::grpc::analyses::tokens(run.input_tokens),
        output_tokens: crate::grpc::analyses::tokens(run.output_tokens),
        cost_microusd: run.cost_microusd.map(crate::grpc::analyses::tokens),
        last_failure: run
            .last_failure
            .map_or(
                crate::proto::AnalysisFailure::Unspecified,
                crate::grpc::analyses::proto_failure,
            )
            .into(),
        summary: run.summary.as_ref().map(|summary| summary.as_str().to_owned()),
        requested_at: Some(crate::grpc::timestamp(run.requested_at)),
        finished_at: run.finished_at.map(crate::grpc::timestamp),
        rejections: rejections
            .iter()
            .filter(|rejection| rejection.analysis_id == run.id)
            .map(crate::grpc::analyses::proto_rejected)
            .collect(),
    }
}

fn proto_settings(found: &database::queries::loops::Loop) -> crate::proto::LoopSettings {
    crate::proto::LoopSettings {
        name: found.name.as_str().to_owned(),
        objective: found.objective.as_str().to_owned(),
        cadence: proto_cadence(found.cadence).into(),
        reads: database::types::loops::LoopRead::ALL
            .into_iter()
            .filter(|read| found.reads.allows(*read))
            .map(|read| proto_read(read).into())
            .collect(),
        runs_per_week_max: crate::grpc::analyses::unsigned((*found.runs_per_week_max).into()),
        tokens_per_week_max: u64::try_from(*found.tokens_per_week_max)
            .unwrap_or_else(|_| unreachable!("a budget is positive")),
    }
}

fn proto_loop(summary: &features::loops::LoopSummary) -> crate::proto::Loop {
    let features::loops::LoopSummary { found, used, last_run, new_suggestions } = summary;
    crate::proto::Loop {
        public_id: found.public_id.to_string(),
        settings: Some(proto_settings(found)),
        paused: found.paused_at.is_some(),
        r#use: Some(crate::proto::LoopUse {
            runs: used.runs,
            tokens: used.tokens,
            cost_microusd: used.cost_microusd,
            spent: proto_spent(features::loops::spent(found, used)).into(),
        }),
        last_run: last_run.as_ref().map(|run| proto_run(run, &[])),
        new_suggestions: *new_suggestions,
        created_at: Some(crate::grpc::timestamp(found.created_at)),
    }
}

fn pull_request_url(suggestion: &database::queries::suggestions::Suggestion) -> Option<String> {
    let number = suggestion.pull_request_number?;
    let issue = suggestion.issue_url.as_ref()?.as_str();
    let (repository, _) = issue.rsplit_once("/issues/")?;
    Some(format!("{repository}/pull/{}", *number))
}

fn proto_suggestion(
    suggestion: &database::queries::suggestions::Suggestion,
) -> crate::proto::Suggestion {
    crate::proto::Suggestion {
        public_id: suggestion.public_id.to_string(),
        title: suggestion.title.as_str().to_owned(),
        problem: suggestion.problem.as_str().to_owned(),
        impact: proto_level(suggestion.impact).into(),
        state: proto_state(suggestion.state).into(),
        issue_number: suggestion.issue_number.map(positive),
        issue_url: suggestion.issue_url.as_ref().map(|url| url.as_str().to_owned()),
        pull_request_number: suggestion.pull_request_number.map(positive),
        pull_request_url: pull_request_url(suggestion),
        dismiss_reason: suggestion.dismiss_reason.as_ref().map(|reason| reason.as_str().to_owned()),
        outcome: suggestion
            .outcome
            .map_or(crate::proto::SuggestionOutcome::Unspecified, proto_outcome)
            .into(),
        outcome_note: suggestion.outcome_note.as_ref().map(|note| note.as_str().to_owned()),
        created_at: Some(crate::grpc::timestamp(suggestion.created_at)),
        state_changed_at: Some(crate::grpc::timestamp(suggestion.state_changed_at)),
    }
}

fn proto_item(listed: &database::queries::suggestions::Listed) -> crate::proto::InboxItem {
    crate::proto::InboxItem {
        suggestion: Some(proto_suggestion(&listed.suggestion)),
        loop_public_id: listed.loop_public_id.to_string(),
        loop_name: listed.loop_name.as_str().to_owned(),
        project_slug: listed.project_slug.as_str().to_owned(),
    }
}

fn proto_signal(
    signal: &database::queries::suggestions::SignalEvidence,
) -> crate::proto::SuggestionSignal {
    crate::proto::SuggestionSignal {
        note: signal.note.as_str().to_owned(),
        kind: crate::grpc::observability::proto_probe_kind(signal.kind),
        query: signal.query.as_str().to_owned(),
        window_start: Some(crate::grpc::timestamp(signal.window_start)),
        window_end: Some(crate::grpc::timestamp(signal.window_end)),
        measure: signal.measure.label().to_owned(),
        series: signal.series.as_ref().map(|series| series.as_str().to_owned()),
        cited_value: signal.cited_value,
        observed_value: signal.observed_value,
    }
}

fn proto_cited_run(
    run: &database::queries::suggestions::RunEvidence,
) -> crate::proto::SuggestionRun {
    crate::proto::SuggestionRun {
        note: run.note.as_str().to_owned(),
        run_id: *run.run_id,
        state: crate::grpc::domain::proto_run_state(run.state),
        ref_name: run.ref_name.to_string(),
        head_sha: run.head_sha.to_string(),
        created_at: Some(crate::grpc::timestamp(run.created_at)),
    }
}

fn proto_detail(
    detail: &database::queries::suggestions::Detail,
    at: time::OffsetDateTime,
    base_url: Option<&str>,
    can_file: bool,
) -> crate::proto::GetSuggestionResponse {
    let suggestion = &detail.listed.suggestion;
    let handoff = suggestion.handoff_until;
    crate::proto::GetSuggestionResponse {
        item: Some(proto_item(&detail.listed)),
        options: detail
            .options
            .iter()
            .enumerate()
            .map(|(position, option)| {
                let draft = features::loops::brief::draft(detail, position, base_url);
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
            })
            .collect(),
        recommended_option: index(suggestion.recommended_position),
        chosen_option: suggestion.chosen_position.map(index),
        signals: detail.signals.iter().map(proto_signal).collect(),
        runs: detail.runs.iter().map(proto_cited_run).collect(),
        events: detail
            .events
            .iter()
            .map(|event| crate::proto::SuggestionEvent {
                state: proto_state(event.state).into(),
                at: Some(crate::grpc::timestamp(event.at)),
            })
            .collect(),
        issue_footer: features::loops::brief::footer(suggestion.public_id, base_url),
        repository: format!(
            "{}/{}",
            detail.listed.github_owner.as_str(),
            detail.listed.github_repo.as_str()
        ),
        can_file,
        being_started: handoff.is_some_and(|until| until > at),
        start_was_interrupted: handoff.is_some_and(|until| until <= at),
    }
}

fn parse<T, E: std::fmt::Display>(field: &'static str, raw: &str) -> Result<T, tonic::Status>
where
    T: TryFrom<String, Error = E>,
{
    raw.replace("\r\n", "\n")
        .trim()
        .to_owned()
        .try_into()
        .map_err(|error: E| crate::grpc::analyses::invalid(field, error))
}

fn parse_optional<T, E: std::fmt::Display>(
    field: &'static str,
    raw: Option<String>,
) -> Result<Option<T>, tonic::Status>
where
    T: TryFrom<String, Error = E>,
{
    raw.filter(|raw| !raw.trim().is_empty()).map(|raw| parse(field, &raw)).transpose()
}

fn parse_reads(
    raw: Vec<crate::proto::LoopRead>,
) -> Result<database::queries::loops::LoopReads, tonic::Status> {
    let mut reads = database::queries::loops::LoopReads::default();
    for read in raw {
        reads = reads.with(match read {
            crate::proto::LoopRead::Runs => database::types::loops::LoopRead::Runs,
            crate::proto::LoopRead::JobLogs => database::types::loops::LoopRead::JobLogs,
            crate::proto::LoopRead::Tests => database::types::loops::LoopRead::Tests,
            crate::proto::LoopRead::Signals => database::types::loops::LoopRead::Signals,
            crate::proto::LoopRead::Insights => database::types::loops::LoopRead::Insights,
            crate::proto::LoopRead::Unspecified => {
                return Err(crate::grpc::analyses::invalid("reads", "must name what to read"));
            },
        });
    }
    if !reads.give_evidence() {
        return Err(crate::grpc::analyses::invalid(
            "reads",
            "choose runs, tests or signals: a suggestion must cite one of them",
        ));
    }
    Ok(reads)
}

fn parse_settings(
    raw: crate::grpc::whole::public::LoopSettings,
) -> Result<database::queries::loops::LoopSettings, tonic::Status> {
    let runs = i16::try_from(raw.runs_per_week_max)
        .ok()
        .filter(|runs| *runs <= database::types::loops::RUNS_PER_WEEK_MAX)
        .and_then(|runs| database::types::PositiveSmallint::try_from(runs).ok())
        .ok_or_else(|| {
            crate::grpc::analyses::invalid("runs_per_week_max", "must be from 1 to 35")
        })?;
    let allowed =
        database::types::loops::TOKENS_PER_WEEK_MIN..=database::types::loops::TOKENS_PER_WEEK_MAX;
    let tokens = i64::try_from(raw.tokens_per_week_max)
        .ok()
        .filter(|tokens| allowed.contains(tokens))
        .and_then(|tokens| database::types::PositiveBigint::try_from(tokens).ok())
        .ok_or_else(|| {
            crate::grpc::analyses::invalid(
                "tokens_per_week_max",
                "must be from 100000 to 100000000",
            )
        })?;
    Ok(database::queries::loops::LoopSettings {
        name: parse("name", &raw.name)?,
        objective: parse("objective", &raw.objective)?,
        cadence: match raw.cadence {
            crate::proto::LoopCadence::Manual => database::types::loops::LoopCadence::Manual,
            crate::proto::LoopCadence::Daily => database::types::loops::LoopCadence::Daily,
            crate::proto::LoopCadence::Weekly => database::types::loops::LoopCadence::Weekly,
            crate::proto::LoopCadence::Unspecified => {
                return Err(crate::grpc::analyses::invalid("cadence", "must be given"));
            },
        },
        reads: parse_reads(raw.reads)?,
        runs_per_week_max: runs,
        tokens_per_week_max: tokens,
    })
}

fn parse_context(
    kind: crate::proto::ContextKind,
    url: Option<String>,
    body: Option<String>,
) -> Result<database::queries::loops::NewContext, tonic::Status> {
    let url: Option<database::types::loops::ContextUrl> = parse_optional("url", url)?;
    let body: Option<database::types::loops::LoopText> = parse_optional("body", body)?;
    match (kind, url, body) {
        (crate::proto::ContextKind::Link, Some(url), body) => {
            Ok(database::queries::loops::NewContext::Link { url, body })
        },
        (crate::proto::ContextKind::Link, None, _) => {
            Err(crate::grpc::analyses::invalid("url", "a link needs its address"))
        },
        (crate::proto::ContextKind::Note, None, Some(body)) => {
            Ok(database::queries::loops::NewContext::Note(body))
        },
        (crate::proto::ContextKind::Instruction, None, Some(body)) => {
            Ok(database::queries::loops::NewContext::Instruction(body))
        },
        (crate::proto::ContextKind::Note | crate::proto::ContextKind::Instruction, Some(_), _) => {
            Err(crate::grpc::analyses::invalid("url", "only a link has an address"))
        },
        (crate::proto::ContextKind::Note | crate::proto::ContextKind::Instruction, None, None) => {
            Err(crate::grpc::analyses::invalid("body", "must be given"))
        },
        (crate::proto::ContextKind::Unspecified, _, _) => {
            Err(crate::grpc::analyses::invalid("kind", "must be given"))
        },
    }
}

fn parse_project(raw: &str) -> Result<features::observability::ProjectLookup, tonic::Status> {
    let public_id = crate::grpc::domain::parse_uuid("project_public_id", raw)?;
    Ok(features::observability::ProjectLookup::PublicId(public_id))
}

fn loop_not_found() -> tonic::Status {
    tonic::Status::not_found("loop not found")
}

fn project_not_found() -> tonic::Status {
    tonic::Status::not_found("project not found")
}

fn suggestion_not_found() -> tonic::Status {
    tonic::Status::not_found("suggestion not found")
}

fn being_started() -> tonic::Status {
    tonic::Status::failed_precondition("someone is starting this suggestion now")
}

fn saved(
    outcome: features::loops::SaveOutcome,
    not_found: fn() -> tonic::Status,
) -> Result<Box<database::queries::loops::Loop>, tonic::Status> {
    match outcome {
        features::loops::SaveOutcome::Saved(found) => Ok(found),
        features::loops::SaveOutcome::NotFound => Err(not_found()),
        features::loops::SaveOutcome::NameTaken => {
            Err(tonic::Status::already_exists("the project has a loop with this name"))
        },
        features::loops::SaveOutcome::TooMany => {
            Err(tonic::Status::resource_exhausted("the project has the most loops it can have"))
        },
    }
}

fn answered(outcome: database::queries::suggestions::AnswerOutcome) -> Result<(), tonic::Status> {
    match outcome {
        database::queries::suggestions::AnswerOutcome::Answered => Ok(()),
        database::queries::suggestions::AnswerOutcome::NotFound => Err(suggestion_not_found()),
        database::queries::suggestions::AnswerOutcome::WrongState(state) => Err(wrong_state(state)),
        database::queries::suggestions::AnswerOutcome::BeingStarted => Err(being_started()),
    }
}

fn wrong_state(state: database::types::loops::SuggestionState) -> tonic::Status {
    let state = state.label().replace('_', " ");
    tonic::Status::failed_precondition(format!("this suggestion is already {state}"))
}

fn spent_message(spent: features::loops::Spent) -> String {
    match spent {
        features::loops::Spent::Runs => {
            "this loop used its runs of the last 7 days: raise its budget or wait".to_owned()
        },
        features::loops::Spent::Tokens => {
            "this loop used its tokens of the last 7 days: raise its budget or wait".to_owned()
        },
        features::loops::Spent::Analyses(spent) => crate::grpc::analyses::budget_message(spent),
    }
}

impl Loops {
    async fn authorize(
        &self,
        metadata: &tonic::metadata::MetadataMap,
    ) -> Result<(), tonic::Status> {
        let token = crate::grpc::audited::bearer_token(metadata)
            .ok_or_else(|| tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION))?;
        crate::grpc::admin::full_session(&self.state.database, &token).await?;
        Ok(())
    }

    async fn write<R, F, Fut>(
        &self,
        metadata: &tonic::metadata::MetadataMap,
        rpc_name: &'static str,
        audit_body: &serde_json::Value,
        action: F,
    ) -> Result<tonic::Response<R>, tonic::Status>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<R, tonic::Status>>,
    {
        let method =
            crate::grpc::audited::method(database::queries::admin_logs::LOOPS_SERVICE, rpc_name);
        crate::grpc::audited::write(&self.state, metadata, method, audit_body, action).await
    }
}

fn audited_settings(raw: &crate::grpc::whole::public::LoopSettings) -> serde_json::Value {
    let reads: Vec<&str> = raw.reads.iter().map(crate::proto::LoopRead::as_str_name).collect();
    serde_json::json!({
        "name": raw.name,
        "objective": raw.objective,
        "cadence": raw.cadence.as_str_name(),
        "reads": reads,
        "runs_per_week_max": raw.runs_per_week_max,
        "tokens_per_week_max": raw.tokens_per_week_max,
    })
}

#[tonic::async_trait]
impl crate::grpc::whole::public::LoopsService for Loops {
    const LIST_INBOX_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const GET_PROJECT_LOOPS_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const GET_LOOP_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const GET_SUGGESTION_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const ADD_CONTEXT_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const REMOVE_CONTEXT_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const CREATE_LOOP_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const UPDATE_LOOP_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SET_LOOP_PAUSED_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const RUN_LOOP_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const START_SUGGESTION_TRANSACTIONS: database::Budget = database::Budget::of(4);
    const DISMISS_SUGGESTION_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const REFLECT_SUGGESTION_TRANSACTIONS: database::Budget = database::Budget::of(3);

    async fn list_inbox(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListInboxRequest>,
    ) -> Result<tonic::Response<crate::proto::ListInboxResponse>, tonic::Status> {
        self.authorize(request.metadata()).await?;
        let tray = match request.into_inner().tray {
            crate::proto::InboxTray::NeedsYou => features::loops::Tray::NeedsYou,
            crate::proto::InboxTray::InFlight => features::loops::Tray::InFlight,
            crate::proto::InboxTray::Done => features::loops::Tray::Done,
            crate::proto::InboxTray::Unspecified => {
                return Err(crate::grpc::analyses::invalid("tray", "must be given"));
            },
        };
        let inbox = features::loops::inbox(&self.state.database, tray)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let count = |tray: features::loops::Tray| {
            inbox
                .counts
                .iter()
                .filter(|(state, _)| tray.states().contains(state))
                .map(|(_, count)| count)
                .sum()
        };
        Ok(tonic::Response::new(crate::proto::ListInboxResponse {
            items: inbox.suggestions.iter().map(proto_item).collect(),
            has_more: inbox.has_more,
            needs_you: count(features::loops::Tray::NeedsYou),
            in_flight: count(features::loops::Tray::InFlight),
            done: count(features::loops::Tray::Done),
        }))
    }

    async fn get_project_loops(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetProjectLoopsRequest>,
    ) -> Result<tonic::Response<crate::proto::GetProjectLoopsResponse>, tonic::Status> {
        self.authorize(request.metadata()).await?;
        let slug = request
            .into_inner()
            .project_slug
            .try_into()
            .map_err(|error| crate::grpc::analyses::invalid("project_slug", error))?;
        let lookup = features::observability::ProjectLookup::Slug(slug);
        let outcome = features::loops::of_project(&self.state.database, lookup)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let features::loops::ProjectLoopsOutcome::Found(found) = outcome else {
            return Err(project_not_found());
        };
        Ok(tonic::Response::new(crate::proto::GetProjectLoopsResponse {
            loops: found.loops.iter().map(proto_loop).collect(),
            context: found.context.into_iter().map(proto_context).collect(),
            project_public_id: found.project.public_id.to_string(),
        }))
    }

    async fn get_loop(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetLoopRequest>,
    ) -> Result<tonic::Response<crate::proto::GetLoopResponse>, tonic::Status> {
        self.authorize(request.metadata()).await?;
        let id = request.into_inner().loop_public_id;
        let id = crate::grpc::domain::parse_uuid("loop_public_id", &id)?;
        let outcome = features::loops::get(&self.state.database, id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let features::loops::LoopOutcome::Found(found) = outcome else {
            return Err(loop_not_found());
        };
        Ok(tonic::Response::new(crate::proto::GetLoopResponse {
            project_slug: found.project.slug.as_str().to_owned(),
            r#loop: Some(proto_loop(&found.summary)),
            runs: found.runs.iter().map(|run| proto_run(run, &found.rejections)).collect(),
            suggestions: found.suggestions.iter().map(proto_suggestion).collect(),
        }))
    }

    async fn get_suggestion(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetSuggestionRequest>,
    ) -> Result<tonic::Response<crate::proto::GetSuggestionResponse>, tonic::Status> {
        self.authorize(request.metadata()).await?;
        let id = request.into_inner().suggestion_public_id;
        let id = crate::grpc::domain::parse_uuid("suggestion_public_id", &id)?;
        let outcome = features::loops::suggestion(&self.state.database, id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let features::loops::SuggestionOutcome::Found { detail, at } = outcome else {
            return Err(suggestion_not_found());
        };
        let opener = self.state.issue_opener.as_deref();
        let base_url = opener
            .and_then(features::insights::IssueOpener::details_base_url)
            .map(|base| base.trim_end_matches('/'));
        let detail = proto_detail(&detail, at, base_url, opener.is_some());
        Ok(tonic::Response::new(detail))
    }

    async fn add_context_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AddContextItemRequest>,
    ) -> Result<tonic::Response<crate::proto::AddContextItemResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "project_public_id": req.project_public_id,
            "kind": req.kind.as_str_name(),
            "title": req.title,
            "url": req.url,
            "body": req.body,
        });
        self.write(&metadata, "AddContextItem", &audit_body, || async {
            let lookup = parse_project(&req.project_public_id)?;
            let title = parse("title", &req.title)?;
            let new = parse_context(req.kind, req.url, req.body)?;
            let outcome = features::loops::add_context(&self.state.database, lookup, title, new)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            match outcome {
                features::loops::AddContextOutcome::Added(item) => {
                    Ok(crate::proto::AddContextItemResponse { item: Some(proto_context(item)) })
                },
                features::loops::AddContextOutcome::ProjectNotFound => Err(project_not_found()),
                features::loops::AddContextOutcome::TooMany => {
                    Err(tonic::Status::resource_exhausted("remove some of the context first"))
                },
            }
        })
        .await
    }

    async fn remove_context_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RemoveContextItemRequest>,
    ) -> Result<tonic::Response<crate::proto::RemoveContextItemResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({ "item_public_id": req.item_public_id });
        self.write(&metadata, "RemoveContextItem", &audit_body, || async {
            let id = crate::grpc::domain::parse_uuid("item_public_id", &req.item_public_id)?;
            let outcome = features::loops::remove_context(&self.state.database, id)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            match outcome {
                features::loops::RemoveContextOutcome::Removed => {
                    Ok(crate::proto::RemoveContextItemResponse {})
                },
                features::loops::RemoveContextOutcome::NotFound => {
                    Err(tonic::Status::not_found("this context is already gone"))
                },
            }
        })
        .await
    }

    async fn create_loop(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CreateLoopRequest>,
    ) -> Result<tonic::Response<crate::proto::CreateLoopResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "project_public_id": req.project_public_id,
            "settings": audited_settings(&req.settings),
        });
        self.write(&metadata, "CreateLoop", &audit_body, || async {
            let lookup = parse_project(&req.project_public_id)?;
            let settings = parse_settings(req.settings)?;
            let outcome = features::loops::create(&self.state.database, lookup, settings)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            let found = saved(outcome, project_not_found)?;
            Ok(crate::proto::CreateLoopResponse { loop_public_id: found.public_id.to_string() })
        })
        .await
    }

    async fn update_loop(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpdateLoopRequest>,
    ) -> Result<tonic::Response<crate::proto::UpdateLoopResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "loop_public_id": req.loop_public_id,
            "settings": audited_settings(&req.settings),
        });
        self.write(&metadata, "UpdateLoop", &audit_body, || async {
            let id = crate::grpc::domain::parse_uuid("loop_public_id", &req.loop_public_id)?;
            let settings = parse_settings(req.settings)?;
            let outcome = features::loops::update(&self.state.database, id, settings)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            saved(outcome, loop_not_found)?;
            Ok(crate::proto::UpdateLoopResponse {})
        })
        .await
    }

    async fn set_loop_paused(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetLoopPausedRequest>,
    ) -> Result<tonic::Response<crate::proto::SetLoopPausedResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body =
            serde_json::json!({ "loop_public_id": req.loop_public_id, "paused": req.paused });
        self.write(&metadata, "SetLoopPaused", &audit_body, || async {
            let id = crate::grpc::domain::parse_uuid("loop_public_id", &req.loop_public_id)?;
            let outcome = features::loops::set_paused(&self.state.database, id, req.paused)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            match outcome {
                features::loops::PauseOutcome::Set { cancelled } => {
                    Ok(crate::proto::SetLoopPausedResponse {
                        cancelled: u32::try_from(cancelled).unwrap_or(u32::MAX),
                    })
                },
                features::loops::PauseOutcome::NotFound => Err(loop_not_found()),
            }
        })
        .await
    }

    async fn run_loop(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RunLoopRequest>,
    ) -> Result<tonic::Response<crate::proto::RunLoopResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({ "loop_public_id": req.loop_public_id });
        self.write(&metadata, "RunLoop", &audit_body, || async {
            let id = crate::grpc::domain::parse_uuid("loop_public_id", &req.loop_public_id)?;
            let outcome = features::loops::run(&self.state.database, id)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            let answer = |run: &database::queries::analyses::Analysis, already_open| {
                Ok(crate::proto::RunLoopResponse {
                    run_public_id: run.public_id.to_string(),
                    already_open,
                })
            };
            match outcome {
                features::loops::RunOutcome::Queued(run) => answer(&run, false),
                features::loops::RunOutcome::AlreadyOpen(run) => answer(&run, true),
                features::loops::RunOutcome::NotFound => Err(loop_not_found()),
                features::loops::RunOutcome::Paused => {
                    Err(tonic::Status::failed_precondition("this loop is paused"))
                },
                features::loops::RunOutcome::ProjectDisabled => {
                    Err(tonic::Status::failed_precondition("project is disabled"))
                },
                features::loops::RunOutcome::BudgetSpent(spent) => {
                    Err(tonic::Status::resource_exhausted(spent_message(spent)))
                },
            }
        })
        .await
    }

    async fn start_suggestion(
        &self,
        request: tonic::Request<crate::grpc::whole::public::StartSuggestionRequest>,
    ) -> Result<tonic::Response<crate::proto::StartSuggestionResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "suggestion_public_id": req.suggestion_public_id,
            "option": req.option,
            "issue_title": req.issue_title,
            "issue_body": req.issue_body,
        });
        self.write(&metadata, "StartSuggestion", &audit_body, || async {
            let id =
                crate::grpc::domain::parse_uuid("suggestion_public_id", &req.suggestion_public_id)?;
            let option = usize::try_from(req.option)
                .map_err(|error| crate::grpc::analyses::invalid("option", error))?;
            let draft = features::loops::brief::Draft::parse(&req.issue_title, &req.issue_body)
                .map_err(|error| crate::grpc::analyses::invalid("issue", error))?;
            let opener = self.state.issue_opener.as_deref();
            let outcome = features::loops::start(&self.state.database, opener, id, option, &draft)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            match outcome {
                features::loops::StartOutcome::Started { issue_number, issue_url } => {
                    Ok(crate::proto::StartSuggestionResponse {
                        issue_number: positive(issue_number),
                        issue_url,
                    })
                },
                features::loops::StartOutcome::FiledButNotRecorded { issue_url } => {
                    Err(tonic::Status::aborted(format!(
                        "GitHub has the issue, but garimpo couldn't record it: {issue_url}. \
                         Close it before you start this suggestion again."
                    )))
                },
                features::loops::StartOutcome::NotFound => Err(suggestion_not_found()),
                features::loops::StartOutcome::NoSuchOption => {
                    Err(crate::grpc::analyses::invalid("option", "the suggestion has no such one"))
                },
                features::loops::StartOutcome::NotNew(state) => Err(wrong_state(state)),
                features::loops::StartOutcome::BeingStarted => Err(being_started()),
                features::loops::StartOutcome::GithubNotConfigured => {
                    Err(tonic::Status::failed_precondition(
                        "garimpo needs its GitHub App to file an issue",
                    ))
                },
                features::loops::StartOutcome::GithubRefused(message) => {
                    Err(tonic::Status::aborted(format!("GitHub filed no issue: {message}")))
                },
                features::loops::StartOutcome::GithubUnconfirmed(message) => {
                    Err(tonic::Status::aborted(format!(
                        "GitHub didn't confirm the issue: {message}. \
                         Look for it in the repository before you start again."
                    )))
                },
            }
        })
        .await
    }

    async fn dismiss_suggestion(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DismissSuggestionRequest>,
    ) -> Result<tonic::Response<crate::proto::DismissSuggestionResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "suggestion_public_id": req.suggestion_public_id,
            "reason": req.reason,
        });
        self.write(&metadata, "DismissSuggestion", &audit_body, || async {
            let id =
                crate::grpc::domain::parse_uuid("suggestion_public_id", &req.suggestion_public_id)?;
            let reason = parse("reason", &req.reason)?;
            let outcome = features::loops::dismiss(&self.state.database, id, reason)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            answered(outcome)?;
            Ok(crate::proto::DismissSuggestionResponse {})
        })
        .await
    }

    async fn reflect_suggestion(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ReflectSuggestionRequest>,
    ) -> Result<tonic::Response<crate::proto::ReflectSuggestionResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "suggestion_public_id": req.suggestion_public_id,
            "outcome": req.outcome.as_str_name(),
            "note": req.note,
        });
        self.write(&metadata, "ReflectSuggestion", &audit_body, || async {
            let id =
                crate::grpc::domain::parse_uuid("suggestion_public_id", &req.suggestion_public_id)?;
            let result = match req.outcome {
                crate::proto::SuggestionOutcome::Worked => {
                    database::types::loops::SuggestionOutcome::Worked
                },
                crate::proto::SuggestionOutcome::DidNotWork => {
                    database::types::loops::SuggestionOutcome::DidNotWork
                },
                crate::proto::SuggestionOutcome::Unclear => {
                    database::types::loops::SuggestionOutcome::Unclear
                },
                crate::proto::SuggestionOutcome::Unspecified => {
                    return Err(crate::grpc::analyses::invalid("outcome", "must be given"));
                },
            };
            let note = parse_optional("note", req.note)?;
            let outcome = features::loops::reflect(&self.state.database, id, result, note)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
            answered(outcome)?;
            Ok(crate::proto::ReflectSuggestionResponse {})
        })
        .await
    }
}
