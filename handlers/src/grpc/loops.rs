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
        database::types::loops::ContextKind::DesignSystem => {
            crate::proto::ContextKind::DesignSystem
        },
        database::types::loops::ContextKind::RepoFile => crate::proto::ContextKind::RepoFile,
    }
}

const fn proto_context_file_status(
    status: database::types::loops::ContextFileStatus,
) -> crate::proto::ContextFileStatus {
    match status {
        database::types::loops::ContextFileStatus::Loaded => {
            crate::proto::ContextFileStatus::Loaded
        },
        database::types::loops::ContextFileStatus::Missing => {
            crate::proto::ContextFileStatus::Missing
        },
        database::types::loops::ContextFileStatus::Oversized => {
            crate::proto::ContextFileStatus::Oversized
        },
        database::types::loops::ContextFileStatus::Unreadable => {
            crate::proto::ContextFileStatus::Unreadable
        },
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
    let kind = proto_context_kind(item.content.kind()).into();
    let as_instruction = item.content.as_instruction();
    let (url, body, file_path) = match item.content {
        database::queries::loops::NewContext::Link { url, body } => {
            (Some(url.into_string()), body.map(database::types::loops::LoopText::into_string), None)
        },
        database::queries::loops::NewContext::Note(body)
        | database::queries::loops::NewContext::Instruction(body) => {
            (None, Some(body.into_string()), None)
        },
        database::queries::loops::NewContext::DesignSystem { url, body } => {
            (Some(url.into_string()), Some(body.into_string()), None)
        },
        database::queries::loops::NewContext::RepoFile { file_path, body, .. } => (
            None,
            body.map(database::types::loops::LoopText::into_string),
            Some(file_path.into_string()),
        ),
    };
    crate::proto::ContextItem {
        public_id: item.public_id.to_string(),
        kind,
        title: item.title.into_string(),
        url,
        body,
        file_path,
        as_instruction,
    }
}

fn proto_context_file(
    file: &database::queries::analyses::ContextFile,
) -> crate::proto::AnalysisContextFile {
    crate::proto::AnalysisContextFile {
        title: file.title.as_str().to_owned(),
        file_path: file.file_path.as_str().to_owned(),
        commit_sha: file.outcome.commit_sha().map(|sha| sha.as_str().to_owned()),
        byte_len: file.outcome.byte_len().map(|len| crate::grpc::analyses::unsigned(*len)),
        status: proto_context_file_status(file.outcome.status()).into(),
    }
}

fn proto_run(
    run: &database::queries::analyses::Analysis,
    rejections: &[database::queries::analyses::Rejection],
    context_files: &[database::queries::analyses::ContextFile],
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
        context_files: context_files
            .iter()
            .filter(|file| file.analysis_id == run.id)
            .map(proto_context_file)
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
        page_url: found.page_url.as_ref().map(|url| url.as_str().to_owned()),
        template: found.template.as_ref().map(|template| template.as_str().to_owned()),
        tour: crate::grpc::analyses::proto_tour(&found.tour),
    }
}

fn proto_template(template: &features::loops::templates::Template) -> crate::proto::LoopTemplate {
    let area = match template.area {
        features::loops::templates::Area::Product => crate::proto::LoopTemplateArea::Product,
        features::loops::templates::Area::Growth => crate::proto::LoopTemplateArea::Growth,
        features::loops::templates::Area::Engineering => {
            crate::proto::LoopTemplateArea::Engineering
        },
    };
    let pages = match template.pages {
        features::loops::templates::Pages::Unused => crate::proto::LoopTemplatePages::Unused,
        features::loops::templates::Pages::Optional => crate::proto::LoopTemplatePages::Optional,
        features::loops::templates::Pages::Needed => crate::proto::LoopTemplatePages::Needed,
        features::loops::templates::Pages::NeededWithCompetitors => {
            crate::proto::LoopTemplatePages::NeededWithCompetitors
        },
        features::loops::templates::Pages::Redesigned => {
            crate::proto::LoopTemplatePages::Redesigned
        },
    };
    crate::proto::LoopTemplate {
        area: area.into(),
        purpose: template.purpose.to_owned(),
        evidence: template.evidence.to_owned(),
        pages: pages.into(),
        settings: Some(crate::proto::LoopSettings {
            name: template.name.to_owned(),
            objective: template.objective.to_owned(),
            cadence: proto_cadence(template.cadence).into(),
            reads: template.reads.iter().map(|read| proto_read(*read).into()).collect(),
            runs_per_week_max: crate::grpc::analyses::unsigned(template.runs_per_week_max.into()),
            tokens_per_week_max: template.tokens_per_week_max.unsigned_abs(),
            page_url: None,
            template: Some(template.slug.to_owned()),
            tour: Vec::new(),
        }),
    }
}

fn proto_loop(
    summary: &features::loops::LoopSummary,
    context_files: &[database::queries::analyses::ContextFile],
) -> crate::proto::Loop {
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
        last_run: last_run.as_ref().map(|run| proto_run(run, &[], context_files)),
        new_suggestions: *new_suggestions,
        created_at: Some(crate::grpc::timestamp(found.created_at)),
    }
}

const fn proto_loop_kind(kind: features::loops::home::LoopKind) -> crate::proto::LoopKind {
    match kind {
        features::loops::home::LoopKind::Custom => crate::proto::LoopKind::Custom,
        features::loops::home::LoopKind::Reliability => crate::proto::LoopKind::Reliability,
        features::loops::home::LoopKind::CiSpeed => crate::proto::LoopKind::CiSpeed,
    }
}

const fn proto_loop_health(health: features::loops::home::LoopHealth) -> crate::proto::LoopHealth {
    match health {
        features::loops::home::LoopHealth::Healthy => crate::proto::LoopHealth::Healthy,
        features::loops::home::LoopHealth::Attention => crate::proto::LoopHealth::Attention,
        features::loops::home::LoopHealth::Critical => crate::proto::LoopHealth::Critical,
    }
}

fn proto_loop_card(card: features::loops::home::LoopCard) -> crate::proto::LoopCard {
    crate::proto::LoopCard {
        id: card.id,
        project_slug: card.project_slug,
        name: card.name,
        kind: proto_loop_kind(card.kind).into(),
        health: proto_loop_health(card.health).into(),
        new_by_day: card.new_by_day.to_vec(),
        counts: Some(crate::proto::LoopCounts {
            needs_you: card.counts.needs_you,
            in_flight: card.counts.in_flight,
            snoozed: card.counts.snoozed,
            done: card.counts.done,
        }),
        top_items: card.top_items.into_iter().map(crate::grpc::inbox::proto_row).collect(),
        paused: card.paused,
        last_activity_at: card.last_activity_at.map(crate::grpc::timestamp),
        created_at: card.created_at.map(crate::grpc::timestamp),
        loop_public_id: card.loop_public_id.map(|id| id.to_string()),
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
        impact: crate::grpc::reviews::proto_level(suggestion.impact).into(),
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
        points: crate::grpc::reviews::proto_points(&signal.points_json),
    }
}

fn proto_page(page: &database::queries::tours::PageEvidence) -> crate::proto::SuggestionPage {
    let item = page.finding_json.as_ref().map(features::tours::Item::stored);
    crate::proto::SuggestionPage {
        url: page.url.as_str().to_owned(),
        label: page.label.as_str().to_owned(),
        is_competitor: page.is_competitor,
        note: page.note.as_str().to_owned(),
        screen: Some(crate::proto::DesignScreen {
            public_id: page.screen_public_id.to_string(),
            viewport: proto_viewport(page.viewport).into(),
            width: crate::grpc::analyses::unsigned((*page.width).into()),
            height: crate::grpc::analyses::unsigned((*page.height).into()),
        }),
        captured_at: Some(crate::grpc::timestamp(page.captured_at)),
        item: item.map(|item| crate::proto::PageItem {
            area: item.area.label().to_owned(),
            element: item.element,
            detail: item.detail,
        }),
        measure: page.measured().map(|measured| crate::proto::PageMeasure {
            name: measured.measure.label().to_owned(),
            value: measured.observed,
        }),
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

const fn proto_viewport(
    viewport: database::types::design::DesignViewport,
) -> crate::proto::DesignViewport {
    match viewport {
        database::types::design::DesignViewport::Desktop => crate::proto::DesignViewport::Desktop,
        database::types::design::DesignViewport::Mobile => crate::proto::DesignViewport::Mobile,
    }
}

fn proto_tokens(tokens: Vec<features::designs::Token>) -> Vec<crate::proto::DesignToken> {
    tokens
        .into_iter()
        .map(|token| crate::proto::DesignToken { value: token.value, uses: token.uses })
        .collect()
}

fn proto_system(system: features::designs::System) -> crate::proto::DesignSystem {
    crate::proto::DesignSystem {
        colors: proto_tokens(system.colors),
        fonts: proto_tokens(system.fonts),
        type_sizes: proto_tokens(system.type_sizes),
        spacing: proto_tokens(system.spacing),
        radii: proto_tokens(system.radii),
        components: proto_tokens(system.components),
        inconsistencies: system.inconsistencies,
    }
}

fn proto_screen(screen: &database::queries::designs::DesignScreen) -> crate::proto::DesignScreen {
    crate::proto::DesignScreen {
        public_id: screen.public_id.to_string(),
        viewport: proto_viewport(screen.viewport).into(),
        width: crate::grpc::analyses::unsigned((*screen.width).into()),
        height: crate::grpc::analyses::unsigned((*screen.height).into()),
    }
}

fn proto_comment(
    comment: &database::queries::designs::DesignComment,
) -> crate::proto::DesignComment {
    crate::proto::DesignComment {
        public_id: comment.public_id.to_string(),
        viewport: proto_viewport(comment.viewport).into(),
        region: comment.region.map(|region| crate::proto::PermilleRegion {
            left: index(region.left()),
            top: index(region.top()),
            width: crate::grpc::analyses::unsigned((*region.width()).into()),
            height: crate::grpc::analyses::unsigned((*region.height()).into()),
        }),
        body: comment.body.as_str().to_owned(),
        created_at: Some(crate::grpc::timestamp(comment.created_at)),
    }
}

fn proto_finding(finding: features::designs::Finding) -> crate::proto::DesignFinding {
    let check = match finding.check {
        features::designs::Check::Contrast => crate::proto::DesignCheck::Contrast,
        features::designs::Check::Labels => crate::proto::DesignCheck::Labels,
        features::designs::Check::FocusOrder => crate::proto::DesignCheck::FocusOrder,
    };
    crate::proto::DesignFinding {
        check: check.into(),
        blocks: finding.blocks,
        viewport: proto_viewport(finding.viewport.into()).into(),
        element: finding.element,
        detail: finding.detail,
    }
}

fn proto_goals(improves: database::queries::designs::Improves) -> Vec<i32> {
    [
        (improves.improves_clarity, crate::proto::DesignGoal::Clarity),
        (improves.improves_conversion, crate::proto::DesignGoal::Conversion),
        (improves.improves_accessibility, crate::proto::DesignGoal::Accessibility),
        (improves.improves_consistency, crate::proto::DesignGoal::Consistency),
    ]
    .into_iter()
    .filter(|(improved, _)| *improved)
    .map(|(_, goal)| goal.into())
    .collect()
}

fn proto_version(
    detail: &database::queries::suggestions::Detail,
    design: &database::queries::designs::Design,
    version: &database::queries::designs::DesignVersion,
    base_url: Option<&str>,
) -> crate::proto::DesignVersion {
    let draft = features::loops::brief::draft_design(detail, design, version, base_url);
    let revised = design.versions.iter().find(|other| Some(other.id) == version.revises_id);
    crate::proto::DesignVersion {
        public_id: version.public_id.to_string(),
        option: index(version.position),
        number: crate::grpc::analyses::unsigned((*version.number).into()),
        revises_number: revised
            .map(|revised| crate::grpc::analyses::unsigned((*revised.number).into())),
        rationale: version.rationale.as_str().to_owned(),
        improves: proto_goals(version.improves),
        html: version.html.as_str().to_owned(),
        css: version.css.as_str().to_owned(),
        accessible: version.accessible,
        findings: features::designs::stored_findings(&version.findings_json)
            .into_iter()
            .map(proto_finding)
            .collect(),
        screens: design.screens_of(Some(version.id)).map(proto_screen).collect(),
        comments: design.comments_on(Some(version.id)).map(proto_comment).collect(),
        issue_title: draft.title,
        issue_body: draft.body,
        created_at: Some(crate::grpc::timestamp(version.created_at)),
    }
}

fn proto_design(
    detail: &database::queries::suggestions::Detail,
    design: &database::queries::designs::Design,
    base_url: Option<&str>,
) -> crate::proto::Design {
    let named = |id: Option<database::types::DesignVersionId>| {
        let found = design.versions.iter().find(|version| Some(version.id) == id);
        found.map(|version| version.public_id.to_string())
    };
    crate::proto::Design {
        page_url: design.page.url.as_str().to_owned(),
        captured_at: Some(crate::grpc::timestamp(design.page.captured_at)),
        system: Some(proto_system(features::designs::System::stored(&design.page.system_json))),
        screens: design.screens_of(None).map(proto_screen).collect(),
        comments: design.comments_on(None).map(proto_comment).collect(),
        versions: design
            .versions
            .iter()
            .map(|version| proto_version(detail, design, version, base_url))
            .collect(),
        revision: design.revision.as_ref().map(|run| proto_run(run, &[], &[])),
        revised_version_public_id: named(
            design.revision.as_ref().and_then(|run| run.revises_version_id),
        ),
        chosen_version_public_id: named(detail.listed.suggestion.chosen_version_id),
        versions_per_option_max: database::queries::designs::VERSIONS_PER_OPTION_MAX.into(),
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
                    risk_level: crate::grpc::reviews::proto_level(option.risk_level).into(),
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
        design: detail.design.as_ref().map(|design| proto_design(detail, design, base_url)),
        pages: detail.pages.iter().map(proto_page).collect(),
        comparison: features::tours::stored_comparison(&suggestion.comparison_json)
            .into_iter()
            .map(|row| crate::proto::ComparedRow {
                aspect: row.aspect,
                ours: row.ours,
                theirs: row.theirs,
            })
            .collect(),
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
    Ok(reads)
}

fn parse_template(
    raw: Option<String>,
) -> Result<Option<database::types::loops::LoopTemplate>, tonic::Status> {
    let template: Option<database::types::loops::LoopTemplate> = parse_optional("template", raw)?;
    let is_known = |slug: &str| features::loops::templates::find(slug).is_some();
    if template.as_ref().is_some_and(|template| !is_known(template.as_str())) {
        return Err(crate::grpc::analyses::invalid("template", "no template has this name"));
    }
    Ok(template)
}

fn parse_tour(
    raw: Vec<crate::grpc::whole::public::TourPage>,
) -> Result<database::types::loops::Tour, tonic::Status> {
    let mut pages = Vec::with_capacity(raw.len());
    for page in raw {
        pages.push(database::types::loops::TourPage {
            url: parse("tour.url", &page.url)?,
            label: parse("tour.label", &page.label)?,
            is_competitor: page.is_competitor,
        });
    }
    pages.try_into().map_err(|error| crate::grpc::analyses::invalid("tour", error))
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
    let settings = database::queries::loops::LoopSettings {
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
        page_url: parse_optional("page_url", raw.page_url)?,
        template: parse_template(raw.template)?,
        tour: parse_tour(raw.tour)?,
    };
    if settings.page_url.is_some() && !settings.tour.is_empty() {
        return Err(crate::grpc::analyses::invalid(
            "tour",
            "a loop either redesigns one page or visits pages",
        ));
    }
    if !settings.has_evidence() {
        return Err(crate::grpc::analyses::invalid(
            "reads",
            "choose runs, tests or signals, or give a page: a suggestion must cite one of them",
        ));
    }
    Ok(settings)
}

fn parse_context(
    kind: crate::proto::ContextKind,
    url: Option<String>,
    body: Option<String>,
    file_path: Option<String>,
    as_instruction: bool,
) -> Result<database::queries::loops::NewContext, tonic::Status> {
    let url: Option<database::types::loops::ContextUrl> = parse_optional("url", url)?;
    let body: Option<database::types::loops::LoopText> = parse_optional("body", body)?;
    let file_path: Option<database::types::loops::ContextFilePath> =
        parse_optional("file_path", file_path)?;
    match (kind, url, body, file_path, as_instruction) {
        (crate::proto::ContextKind::Link, Some(url), body, None, false) => {
            Ok(database::queries::loops::NewContext::Link { url, body })
        },
        (crate::proto::ContextKind::Link, None, _, _, _) => {
            Err(crate::grpc::analyses::invalid("url", "a link needs its address"))
        },
        (crate::proto::ContextKind::Note, None, Some(body), None, false) => {
            Ok(database::queries::loops::NewContext::Note(body))
        },
        (crate::proto::ContextKind::Instruction, None, Some(body), None, false) => {
            Ok(database::queries::loops::NewContext::Instruction(body))
        },
        (crate::proto::ContextKind::RepoFile, None, body, Some(file_path), as_instruction) => {
            Ok(database::queries::loops::NewContext::RepoFile { file_path, as_instruction, body })
        },
        (crate::proto::ContextKind::RepoFile, None, _, None, _) => {
            Err(crate::grpc::analyses::invalid("file_path", "a repository file needs its path"))
        },
        (crate::proto::ContextKind::DesignSystem, _, _, _, _) => {
            Err(crate::grpc::analyses::invalid("kind", "a design loop writes this itself"))
        },
        (crate::proto::ContextKind::Unspecified, _, _, _, _) => {
            Err(crate::grpc::analyses::invalid("kind", "must be given"))
        },
        (_, Some(_), _, _, _) => {
            Err(crate::grpc::analyses::invalid("url", "only a link has an address"))
        },
        (_, _, _, Some(_), _) => {
            Err(crate::grpc::analyses::invalid("file_path", "only a repository file has a path"))
        },
        (_, _, _, _, true) => Err(crate::grpc::analyses::invalid(
            "as_instruction",
            "only a repository file can set as_instruction",
        )),
        (
            crate::proto::ContextKind::Note | crate::proto::ContextKind::Instruction,
            None,
            None,
            None,
            false,
        ) => Err(crate::grpc::analyses::invalid("body", "must be given")),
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
        features::loops::SaveOutcome::Misfit(misfit) => {
            let field = match misfit {
                features::loops::templates::Misfit::Redesign => "page_url",
                features::loops::templates::Misfit::Pages => "tour",
                features::loops::templates::Misfit::Reads => "reads",
            };
            Err(crate::grpc::analyses::invalid(field, misfit))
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

fn queued(
    outcome: features::loops::RunOutcome,
) -> Result<(Box<database::queries::analyses::Analysis>, bool), tonic::Status> {
    match outcome {
        features::loops::RunOutcome::Queued(run) => Ok((run, false)),
        features::loops::RunOutcome::AlreadyOpen(run) => Ok((run, true)),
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
}

fn commented(outcome: database::queries::designs::CommentOutcome) -> Result<(), tonic::Status> {
    match outcome {
        database::queries::designs::CommentOutcome::Saved => Ok(()),
        database::queries::designs::CommentOutcome::NotFound => {
            Err(tonic::Status::not_found("this part of the design is gone"))
        },
        database::queries::designs::CommentOutcome::NotNew(state) => Err(wrong_state(state)),
        database::queries::designs::CommentOutcome::TooMany => {
            Err(tonic::Status::resource_exhausted("remove some comments first"))
        },
    }
}

fn parse_region(
    raw: &crate::grpc::whole::public::PermilleRegion,
) -> Result<database::types::design::Region, tonic::Status> {
    let side = |raw: u32| i16::try_from(raw).ok();
    side(raw.left)
        .zip(side(raw.top))
        .zip(side(raw.width).zip(side(raw.height)))
        .and_then(|((left, top), (width, height))| {
            database::types::design::Region::new(left, top, width, height)
        })
        .ok_or_else(|| crate::grpc::analyses::invalid("region", "must be inside the screen"))
}

pub(super) fn started(
    outcome: features::loops::StartOutcome,
) -> Result<(database::types::PositiveInteger, String), tonic::Status> {
    match outcome {
        features::loops::StartOutcome::Started { issue_number, issue_url } => {
            Ok((issue_number, issue_url))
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
        features::loops::StartOutcome::NeedsVersion => Err(crate::grpc::analyses::invalid(
            "design_version_public_id",
            "pick a version of the design",
        )),
        features::loops::StartOutcome::NoSuchVersion => Err(crate::grpc::analyses::invalid(
            "design_version_public_id",
            "the option has no such version",
        )),
        features::loops::StartOutcome::NotAccessible => Err(tonic::Status::failed_precondition(
            "this version fails its accessibility checks: ask for a revision first",
        )),
        features::loops::StartOutcome::NotNew(state) => Err(wrong_state(state)),
        features::loops::StartOutcome::BeingStarted => Err(being_started()),
        features::loops::StartOutcome::GithubNotConfigured => {
            Err(tonic::Status::failed_precondition("garimpo needs its GitHub App to file an issue"))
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
}

impl Loops {
    fn around(&self) -> features::inbox::detail::Around<'_> {
        let opener = self.state.issue_opener.as_deref();
        features::inbox::detail::Around {
            config: self.state.sentinel_config.as_ref(),
            base_url: opener.and_then(features::insights::IssueOpener::details_base_url),
            can_file: opener.is_some(),
        }
    }

    async fn watch(
        &self,
        id: features::inbox::item::ItemId,
        plan: Option<sentinel::check::Plan>,
        solution: Option<database::types::NonEmptyText>,
        by: database::types::Uuidv7,
    ) {
        let Some(plan) = plan else { return };
        let opened =
            features::fixes::acts::open(&self.state.database, id, &plan, solution, Some(by));
        match opened.await {
            Ok(features::fixes::acts::OpenOutcome::Opened) => {},
            Ok(outcome) => {
                tracing::warn!(?outcome, "an item was started, but its checks weren't saved");
            },
            Err(error) => {
                tracing::error!(%error, "an item was started, but its checks weren't saved");
            },
        }
    }

    async fn start_item(
        &self,
        request: crate::grpc::whole::public::StartInboxItemRequest,
        by: database::types::Uuidv7,
    ) -> Result<crate::proto::StartInboxItemResponse, tonic::Status> {
        let pool = &self.state.database;
        let id = crate::grpc::inbox::parse_ref(&request.item)?;
        let edited = request.plan.map(crate::grpc::inbox::fix::parse_edit).transpose()?;
        let preparing = features::fixes::acts::prepare(pool, self.around(), id.clone(), edited);
        let prepared =
            Box::pin(preparing).await.map_err(|error| crate::grpc::database_status(&error))?;
        let features::fixes::acts::Prepared { plan, is_again } = match prepared {
            features::fixes::acts::PrepareOutcome::Prepared(prepared) => *prepared,
            features::fixes::acts::PrepareOutcome::NotFound => {
                return Err(tonic::Status::not_found("this item is gone"));
            },
            features::fixes::acts::PrepareOutcome::BadPlan(
                changed @ features::fixes::plan::BadPlan::Changed,
            ) => return Err(tonic::Status::failed_precondition(changed.to_string())),
            features::fixes::acts::PrepareOutcome::BadPlan(bad) => {
                return Err(crate::grpc::analyses::invalid("plan", bad));
            },
        };
        let solution = crate::grpc::inbox::detail::parse_note(&request.solution_title)?;
        let option = usize::try_from(request.option)
            .map_err(|error| crate::grpc::analyses::invalid("option", error))?;
        let draft = request
            .text
            .map(|text| features::loops::brief::Draft::parse(&text.title, &text.body))
            .transpose()
            .map_err(|error| crate::grpc::analyses::invalid("text", error))?;
        let needs_text = || crate::grpc::analyses::invalid("text", "must be given");
        let status = |error: database::Error| crate::grpc::database_status(&error);
        let opener = self.state.issue_opener.as_deref();
        if is_again {
            let draft = draft.ok_or_else(needs_text)?;
            let again = features::fixes::acts::again(
                pool,
                opener,
                self.around(),
                id.clone(),
                &draft,
                Some(by),
            );
            let filed = crate::grpc::inbox::fix::answered(Box::pin(again).await.map_err(status)?)?;
            self.watch(id, plan, solution, by).await;
            let filed = crate::proto::start_inbox_item_response::Outcome::Filed(filed);
            return Ok(crate::proto::StartInboxItemResponse { outcome: Some(filed) });
        }
        let (issue_number, issue_url) = match id.clone() {
            features::inbox::item::ItemId::Finding(fingerprint) => {
                let config = self
                    .state
                    .sentinel_config
                    .as_ref()
                    .ok_or_else(crate::grpc::sentinel::not_configured)?;
                let digest = request.digest.map(features::sentinel::suggestions::TextDigest::from);
                let filing = match draft {
                    Some(draft) => {
                        let digest = digest.ok_or_else(|| {
                            crate::grpc::analyses::invalid("digest", "must be given")
                        })?;
                        let solution = solution.clone();
                        let written =
                            features::sentinel::filing::Written { draft, digest, solution };
                        features::sentinel::suggestions::FilingRequest::Written(Box::new(written))
                    },
                    None => features::sentinel::suggestions::FilingRequest::Shown(digest),
                };
                let config = std::sync::Arc::clone(config);
                let outcome =
                    features::sentinel::file_issue(pool, config, fingerprint, filing, Some(by))
                        .await
                        .map_err(status)?;
                let (_, action) = crate::grpc::sentinel::queued(outcome)?;
                self.watch(id, plan, solution, by).await;
                let queued =
                    crate::proto::start_inbox_item_response::Outcome::QueuedActionId(*action.id);
                return Ok(crate::proto::StartInboxItemResponse { outcome: Some(queued) });
            },
            features::inbox::item::ItemId::Insight(id) => {
                let draft = draft.ok_or_else(needs_text)?;
                let found = features::insights::handoff(
                    pool,
                    opener,
                    id,
                    Some(option),
                    Some(&draft),
                    Some(by),
                );
                let (_, number, url) = crate::grpc::ci::handed_off(found.await.map_err(status)?)?;
                (number, url)
            },
            features::inbox::item::ItemId::Suggestion(id) => {
                let draft = draft.ok_or_else(needs_text)?;
                let version = request
                    .design_version_public_id
                    .map(|raw| crate::grpc::domain::parse_uuid("design_version_public_id", &raw))
                    .transpose()?;
                let by = Some(by);
                let outcome = features::loops::start(pool, opener, id, option, version, &draft, by)
                    .await
                    .map_err(status)?;
                started(outcome)?
            },
        };
        self.watch(id, plan, solution, by).await;
        let filed =
            crate::proto::InboxFiledIssue { number: positive(issue_number), url: issue_url };
        let filed = crate::proto::start_inbox_item_response::Outcome::Filed(filed);
        Ok(crate::proto::StartInboxItemResponse { outcome: Some(filed) })
    }
}

fn audited_ref(raw: &crate::grpc::whole::public::InboxRef) -> serde_json::Value {
    serde_json::json!({ "kind": raw.kind.as_str_name(), "id": raw.id })
}

fn did(outcome: features::inbox::deeds::DeedOutcome) -> Result<(), tonic::Status> {
    match outcome {
        features::inbox::deeds::DeedOutcome::Done => Ok(()),
        features::inbox::deeds::DeedOutcome::NotFound => {
            Err(tonic::Status::not_found("this item is gone"))
        },
        features::inbox::deeds::DeedOutcome::NotNow(why) => {
            Err(tonic::Status::failed_precondition(why))
        },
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
        "page_url": raw.page_url,
        "template": raw.template,
        "tour": raw.tour.iter().map(|page| page.url.as_str()).collect::<Vec<&str>>(),
    })
}

#[tonic::async_trait]
impl crate::grpc::whole::public::LoopsService for Loops {
    const LIST_INBOX_TRANSACTIONS: database::Budget = database::Budget::of(6);
    const LIST_LOOPS_TRANSACTIONS: database::Budget = database::Budget::of(7);
    const LIST_SOURCE_CHECKS_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const COUNT_ACT_NOW_TRANSACTIONS: database::Budget = database::Budget::of(5);
    const GET_INBOX_SUMMARY_TRANSACTIONS: database::Budget = database::Budget::of(6);
    const SET_INBOX_GRADE_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const GET_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(5);
    const START_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(7);
    const ARCHIVE_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SET_INBOX_HEART_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SNOOZE_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const UNMUTE_INBOX_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const CHECK_FIX_NOW_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const OVERRULE_FIX_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const ANSWER_FIX_ISSUE_TRANSACTIONS: database::Budget = database::Budget::of(4);
    const GET_PROJECT_LOOPS_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const GET_LOOP_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const GET_SUGGESTION_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const ADD_CONTEXT_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const UPDATE_CONTEXT_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const REMOVE_CONTEXT_ITEM_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const CREATE_LOOP_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const UPDATE_LOOP_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SET_LOOP_PAUSED_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const RUN_LOOP_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const START_SUGGESTION_TRANSACTIONS: database::Budget = database::Budget::of(4);
    const DISMISS_SUGGESTION_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const REFLECT_SUGGESTION_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const GET_DESIGN_SCREEN_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const COMMENT_ON_DESIGN_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const REMOVE_DESIGN_COMMENT_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const REVISE_DESIGN_TRANSACTIONS: database::Budget = database::Budget::of(3);

    async fn list_inbox(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListInboxRequest>,
    ) -> Result<tonic::Response<crate::proto::ListInboxResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let query = crate::grpc::inbox::parse_query(request.into_inner())?;
        let config = self.state.sentinel_config.as_ref();
        let inbox = features::inbox::inbox(&self.state.database, config, &query)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::grpc::inbox::proto_inbox(inbox)))
    }

    async fn list_source_checks(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListSourceChecksRequest>,
    ) -> Result<tonic::Response<crate::proto::ListSourceChecksResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let checks = features::checks::list(&self.state.database)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::ListSourceChecksResponse {
            checks: checks.into_iter().map(crate::grpc::inbox::proto_check).collect(),
        }))
    }

    async fn count_act_now(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CountActNowRequest>,
    ) -> Result<tonic::Response<crate::proto::CountActNowResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let found = features::inbox::count_act_now(&self.state.database)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::CountActNowResponse {
            problems: found.problems,
            is_partial: found.is_partial,
        }))
    }

    async fn get_inbox_summary(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetInboxSummaryRequest>,
    ) -> Result<tonic::Response<crate::proto::GetInboxSummaryResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let found = features::inbox::summary(&self.state.database)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::grpc::inbox::proto_summary(found)))
    }

    async fn set_inbox_grade(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetInboxGradeRequest>,
    ) -> Result<tonic::Response<crate::proto::SetInboxGradeResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "kind": body.item.kind.as_str_name(),
            "id": body.item.id,
            "grade": body.grade.as_str_name(),
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "SetInboxGrade"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let grade = crate::grpc::inbox::parse_grade(body.grade);
                let outcome = features::inbox::set_grade(&self.state.database, id, grade, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::inbox::SetGradeOutcome::Set { grade, reason } => {
                        Ok(crate::proto::SetInboxGradeResponse {
                            grade: crate::grpc::inbox::proto_grade(grade).into(),
                            reason,
                        })
                    },
                    features::inbox::SetGradeOutcome::NotFound => {
                        Err(tonic::Status::not_found("this item is gone"))
                    },
                }
            },
        )
        .await
    }

    async fn get_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::GetInboxItemResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let id = crate::grpc::inbox::parse_ref(&request.into_inner().item)?;
        let keys = features::inbox::detail::Keys {
            cipher: &*self.state.cipher,
            indexes: &self.state.indexes,
        };
        let pool = &self.state.database;
        let found = Box::pin(features::inbox::detail::get(pool, keys, self.around(), id))
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match found {
            features::inbox::detail::GetOutcome::Found(page) => {
                Ok(tonic::Response::new(crate::grpc::inbox::detail::proto_detail(*page)))
            },
            features::inbox::detail::GetOutcome::NotFound => {
                Err(tonic::Status::not_found("this item is gone"))
            },
        }
    }

    async fn start_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::StartInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::StartInboxItemResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "option": body.option,
            "solution_title": body.solution_title,
            "issue_title": body.text.as_ref().map(|text| text.title.as_str()),
            "issue_body": body.text.as_ref().map(|text| text.body.as_str()),
            "digest": body.digest,
            "design_version_public_id": body.design_version_public_id,
            "plan": body.plan.as_ref().map(crate::grpc::inbox::fix::audited_plan),
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "StartInboxItem"),
            &audit_body,
            |by| self.start_item(body, by),
        )
        .await
    }

    async fn archive_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ArchiveInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::ArchiveInboxItemResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "reason": body.reason.as_str_name(),
            "note": body.note,
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "ArchiveInboxItem"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let reason = crate::grpc::inbox::detail::parse_reason(body.reason)?;
                let note = crate::grpc::inbox::detail::parse_note(&body.note)?;
                let pool = &self.state.database;
                let outcome = features::inbox::deeds::archive(pool, id, reason, note, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::ArchiveInboxItemResponse {})
            },
        )
        .await
    }

    async fn set_inbox_heart(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetInboxHeartRequest>,
    ) -> Result<tonic::Response<crate::proto::SetInboxHeartResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "is_hearted": body.is_hearted,
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "SetInboxHeart"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let pool = &self.state.database;
                let outcome =
                    features::inbox::deeds::set_heart(pool, id, body.is_hearted, Some(by))
                        .await
                        .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::SetInboxHeartResponse {})
            },
        )
        .await
    }

    async fn snooze_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SnoozeInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::SnoozeInboxItemResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "hours": body.hours,
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "SnoozeInboxItem"),
            &audit_body,
            |by| async move {
                let features::inbox::item::ItemId::Finding(fingerprint) =
                    crate::grpc::inbox::parse_ref(&body.item)?
                else {
                    return Err(crate::grpc::analyses::invalid("item", "only a finding can wait"));
                };
                let length = crate::grpc::sentinel::parse_snooze(body.hours)?;
                let pool = &self.state.database;
                let outcome = features::inbox::deeds::snooze(pool, fingerprint, length, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::SnoozeInboxItemResponse {})
            },
        )
        .await
    }

    async fn unmute_inbox_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UnmuteInboxItemRequest>,
    ) -> Result<tonic::Response<crate::proto::UnmuteInboxItemResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({ "item": audited_ref(&body.item) });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "UnmuteInboxItem"),
            &audit_body,
            |by| async move {
                let features::inbox::item::ItemId::Finding(fingerprint) =
                    crate::grpc::inbox::parse_ref(&body.item)?
                else {
                    return Err(crate::grpc::analyses::invalid(
                        "item",
                        "only a finding can be muted",
                    ));
                };
                let pool = &self.state.database;
                let outcome = features::inbox::deeds::unmute(pool, fingerprint, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::UnmuteInboxItemResponse {})
            },
        )
        .await
    }

    async fn check_fix_now(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CheckFixNowRequest>,
    ) -> Result<tonic::Response<crate::proto::CheckFixNowResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({ "item": audited_ref(&body.item) });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "CheckFixNow"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let config = self.state.sentinel_config.as_ref();
                let asking =
                    features::fixes::acts::check_now(&self.state.database, config, id, Some(by));
                let outcome =
                    Box::pin(asking).await.map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::CheckFixNowResponse {})
            },
        )
        .await
    }

    async fn overrule_fix(
        &self,
        request: tonic::Request<crate::grpc::whole::public::OverruleFixRequest>,
    ) -> Result<tonic::Response<crate::proto::OverruleFixResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "verdict": body.verdict.as_str_name(),
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "OverruleFix"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let verdict = crate::grpc::inbox::fix::parse_verdict(body.verdict)?;
                let pool = &self.state.database;
                let outcome = features::fixes::acts::overrule(pool, id, verdict, Some(by))
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                did(outcome)?;
                Ok(crate::proto::OverruleFixResponse {})
            },
        )
        .await
    }

    async fn answer_fix_issue(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AnswerFixIssueRequest>,
    ) -> Result<tonic::Response<crate::proto::AnswerFixIssueResponse>, tonic::Status> {
        let (metadata, _, body) = request.into_parts();
        let audit_body = serde_json::json!({
            "item": audited_ref(&body.item),
            "answer": body.answer.as_str_name(),
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "AnswerFixIssue"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::inbox::parse_ref(&body.item)?;
                let answer = crate::grpc::inbox::fix::parse_answer(body.answer)?;
                let opener = self.state.issue_opener.as_deref();
                let answering = features::fixes::acts::answer(
                    &self.state.database,
                    opener,
                    self.around(),
                    id,
                    answer,
                    Some(by),
                );
                let outcome = Box::pin(answering)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                let issue = Some(crate::grpc::inbox::fix::answered(outcome)?);
                Ok(crate::proto::AnswerFixIssueResponse { issue })
            },
        )
        .await
    }

    async fn get_project_loops(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetProjectLoopsRequest>,
    ) -> Result<tonic::Response<crate::proto::GetProjectLoopsResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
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
            loops: found
                .loops
                .iter()
                .map(|summary| proto_loop(summary, &found.context_files))
                .collect(),
            context: found.context.into_iter().map(proto_context).collect(),
            project_public_id: found.project.public_id.to_string(),
            templates: features::loops::templates::ALL.iter().map(proto_template).collect(),
        }))
    }

    async fn list_loops(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListLoopsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListLoopsResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let project_slug = request
            .into_inner()
            .project_slug
            .map(|slug| slug.trim().to_owned())
            .filter(|slug| !slug.is_empty());
        let config = self.state.sentinel_config.as_ref();
        let home = features::loops::home::list_all(&self.state.database, config, project_slug)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::ListLoopsResponse {
            loops: home.loops.into_iter().map(proto_loop_card).collect(),
            project_slugs: home.project_slugs,
            missing: home
                .missing
                .into_iter()
                .map(|kind| crate::grpc::inbox::proto_kind(kind).into())
                .collect(),
            is_cut: home.is_cut,
            sentinel_paused: home.sentinel_paused,
        }))
    }

    async fn get_loop(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetLoopRequest>,
    ) -> Result<tonic::Response<crate::proto::GetLoopResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let id = request.into_inner().loop_public_id;
        let id = crate::grpc::domain::parse_uuid("loop_public_id", &id)?;
        let outcome = features::loops::get(&self.state.database, id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let features::loops::LoopOutcome::Found(found) = outcome else {
            return Err(loop_not_found());
        };
        let template = features::loops::templates::of(&found.summary.found).map(|template| {
            assert_eq!(found.summary.found.template.as_deref(), Some(template.slug));
            proto_template(template)
        });
        Ok(tonic::Response::new(crate::proto::GetLoopResponse {
            project_slug: found.project.slug.as_str().to_owned(),
            r#loop: Some(proto_loop(&found.summary, &found.context_files)),
            runs: found
                .runs
                .iter()
                .map(|run| proto_run(run, &found.rejections, &found.context_files))
                .collect(),
            suggestions: found.suggestions.iter().map(proto_suggestion).collect(),
            template,
        }))
    }

    async fn get_suggestion(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetSuggestionRequest>,
    ) -> Result<tonic::Response<crate::proto::GetSuggestionResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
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
            "file_path": req.file_path,
            "as_instruction": req.as_instruction,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "AddContextItem"),
            &audit_body,
            || async {
                let lookup = parse_project(&req.project_public_id)?;
                let title = parse("title", &req.title)?;
                let new =
                    parse_context(req.kind, req.url, req.body, req.file_path, req.as_instruction)?;
                let outcome =
                    features::loops::add_context(&self.state.database, lookup, title, new)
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
            },
        )
        .await
    }

    async fn update_context_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpdateContextItemRequest>,
    ) -> Result<tonic::Response<crate::proto::UpdateContextItemResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "item_public_id": req.item_public_id,
            "kind": req.kind.as_str_name(),
            "title": req.title,
            "url": req.url,
            "body": req.body,
            "file_path": req.file_path,
            "as_instruction": req.as_instruction,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "UpdateContextItem"),
            &audit_body,
            || async {
                let id = crate::grpc::domain::parse_uuid("item_public_id", &req.item_public_id)?;
                let title = parse("title", &req.title)?;
                let new =
                    parse_context(req.kind, req.url, req.body, req.file_path, req.as_instruction)?;
                let outcome = features::loops::update_context(&self.state.database, id, title, new)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::loops::UpdateContextOutcome::Updated(item) => {
                        Ok(crate::proto::UpdateContextItemResponse {
                            item: Some(proto_context(item)),
                        })
                    },
                    features::loops::UpdateContextOutcome::NotFound => {
                        Err(tonic::Status::not_found("this context is already gone"))
                    },
                    features::loops::UpdateContextOutcome::ReadOnly => {
                        Err(tonic::Status::failed_precondition(
                            "a design system context item is refreshed by garimpo",
                        ))
                    },
                }
            },
        )
        .await
    }

    async fn remove_context_item(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RemoveContextItemRequest>,
    ) -> Result<tonic::Response<crate::proto::RemoveContextItemResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({ "item_public_id": req.item_public_id });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "RemoveContextItem"),
            &audit_body,
            || async {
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
            },
        )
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
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "CreateLoop"),
            &audit_body,
            || async {
                let lookup = parse_project(&req.project_public_id)?;
                let settings = parse_settings(req.settings)?;
                let outcome = features::loops::create(&self.state.database, lookup, settings)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                let found = saved(outcome, project_not_found)?;
                Ok(crate::proto::CreateLoopResponse { loop_public_id: found.public_id.to_string() })
            },
        )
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
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "UpdateLoop"),
            &audit_body,
            || async {
                let id = crate::grpc::domain::parse_uuid("loop_public_id", &req.loop_public_id)?;
                let settings = parse_settings(req.settings)?;
                let outcome = features::loops::update(&self.state.database, id, settings)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                saved(outcome, loop_not_found)?;
                Ok(crate::proto::UpdateLoopResponse {})
            },
        )
        .await
    }

    async fn set_loop_paused(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetLoopPausedRequest>,
    ) -> Result<tonic::Response<crate::proto::SetLoopPausedResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body =
            serde_json::json!({ "loop_public_id": req.loop_public_id, "paused": req.paused });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "SetLoopPaused"),
            &audit_body,
            || async {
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
            },
        )
        .await
    }

    async fn run_loop(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RunLoopRequest>,
    ) -> Result<tonic::Response<crate::proto::RunLoopResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({ "loop_public_id": req.loop_public_id });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "RunLoop"),
            &audit_body,
            || async {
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
                let (run, already_open) = queued(outcome)?;
                answer(&run, already_open)
            },
        )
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
            "design_version_public_id": req.design_version_public_id,
        });
        crate::grpc::audited::write_as(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "StartSuggestion"),
            &audit_body,
            |by| async move {
                let id = crate::grpc::domain::parse_uuid(
                    "suggestion_public_id",
                    &req.suggestion_public_id,
                )?;
                let option = usize::try_from(req.option)
                    .map_err(|error| crate::grpc::analyses::invalid("option", error))?;
                let version = req
                    .design_version_public_id
                    .map(|raw| crate::grpc::domain::parse_uuid("design_version_public_id", &raw))
                    .transpose()?;
                let draft = features::loops::brief::Draft::parse(&req.issue_title, &req.issue_body)
                    .map_err(|error| crate::grpc::analyses::invalid("issue", error))?;
                let opener = self.state.issue_opener.as_deref();
                let outcome = features::loops::start(
                    &self.state.database,
                    opener,
                    id,
                    option,
                    version,
                    &draft,
                    Some(by),
                )
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
                let (issue_number, issue_url) = started(outcome)?;
                Ok(crate::proto::StartSuggestionResponse {
                    issue_number: positive(issue_number),
                    issue_url,
                })
            },
        )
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
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "DismissSuggestion"),
            &audit_body,
            || async {
                let id = crate::grpc::domain::parse_uuid(
                    "suggestion_public_id",
                    &req.suggestion_public_id,
                )?;
                let reason = parse("reason", &req.reason)?;
                let outcome = features::loops::dismiss(&self.state.database, id, reason)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                answered(outcome)?;
                Ok(crate::proto::DismissSuggestionResponse {})
            },
        )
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
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "ReflectSuggestion"),
            &audit_body,
            || async {
                let id = crate::grpc::domain::parse_uuid(
                    "suggestion_public_id",
                    &req.suggestion_public_id,
                )?;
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
            },
        )
        .await
    }

    async fn get_design_screen(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetDesignScreenRequest>,
    ) -> Result<tonic::Response<crate::proto::GetDesignScreenResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let req = request.into_inner();
        let suggestion =
            crate::grpc::domain::parse_uuid("suggestion_public_id", &req.suggestion_public_id)?;
        let screen = crate::grpc::domain::parse_uuid("screen_public_id", &req.screen_public_id)?;
        let found = features::loops::screen(&self.state.database, suggestion, screen)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match found {
            features::loops::ScreenOutcome::Found(image) => {
                let image_webp = image.into_vec();
                Ok(tonic::Response::new(crate::proto::GetDesignScreenResponse { image_webp }))
            },
            features::loops::ScreenOutcome::NotFound => {
                Err(tonic::Status::not_found("screen not found"))
            },
        }
    }

    async fn comment_on_design(
        &self,
        request: tonic::Request<crate::grpc::whole::public::CommentOnDesignRequest>,
    ) -> Result<tonic::Response<crate::proto::CommentOnDesignResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "suggestion_public_id": req.suggestion_public_id,
            "version_public_id": req.version_public_id,
            "viewport": req.viewport.as_str_name(),
            "body": req.body,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "CommentOnDesign"),
            &audit_body,
            || async {
                let id = crate::grpc::domain::parse_uuid(
                    "suggestion_public_id",
                    &req.suggestion_public_id,
                )?;
                let version = req
                    .version_public_id
                    .map(|raw| crate::grpc::domain::parse_uuid("version_public_id", &raw))
                    .transpose()?;
                let new = database::queries::designs::NewComment {
                    version,
                    viewport: crate::grpc::analyses::parse_viewport(req.viewport)?,
                    region: req.region.as_ref().map(parse_region).transpose()?,
                    body: parse("body", &req.body)?,
                };
                let outcome = features::loops::comment(&self.state.database, id, new)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                commented(outcome)?;
                Ok(crate::proto::CommentOnDesignResponse {})
            },
        )
        .await
    }

    async fn remove_design_comment(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RemoveDesignCommentRequest>,
    ) -> Result<tonic::Response<crate::proto::RemoveDesignCommentResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "suggestion_public_id": req.suggestion_public_id,
            "comment_public_id": req.comment_public_id,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "RemoveDesignComment"),
            &audit_body,
            || async {
                let id = crate::grpc::domain::parse_uuid(
                    "suggestion_public_id",
                    &req.suggestion_public_id,
                )?;
                let comment =
                    crate::grpc::domain::parse_uuid("comment_public_id", &req.comment_public_id)?;
                let outcome = features::loops::remove_comment(&self.state.database, id, comment)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                commented(outcome)?;
                Ok(crate::proto::RemoveDesignCommentResponse {})
            },
        )
        .await
    }

    async fn revise_design(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ReviseDesignRequest>,
    ) -> Result<tonic::Response<crate::proto::ReviseDesignResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "suggestion_public_id": req.suggestion_public_id,
            "version_public_id": req.version_public_id,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            crate::grpc::audited::method!(Loops, "ReviseDesign"),
            &audit_body,
            || async {
                let id = crate::grpc::domain::parse_uuid(
                    "suggestion_public_id",
                    &req.suggestion_public_id,
                )?;
                let version =
                    crate::grpc::domain::parse_uuid("version_public_id", &req.version_public_id)?;
                let outcome = features::loops::revise(&self.state.database, id, version)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::loops::ReviseOutcome::Run(outcome) => {
                        let (run, already_open) = queued(*outcome)?;
                        Ok(crate::proto::ReviseDesignResponse {
                            run_public_id: run.public_id.to_string(),
                            already_open,
                        })
                    },
                    features::loops::ReviseOutcome::NotFound => Err(suggestion_not_found()),
                    features::loops::ReviseOutcome::NoSuchVersion => {
                        Err(tonic::Status::not_found("the design has no such version"))
                    },
                    features::loops::ReviseOutcome::NotNew(state) => Err(wrong_state(state)),
                    features::loops::ReviseOutcome::BeingStarted => Err(being_started()),
                    features::loops::ReviseOutcome::NothingToChange => {
                        Err(tonic::Status::failed_precondition(
                            "say what to change in a comment on this version first",
                        ))
                    },
                    features::loops::ReviseOutcome::TooManyVersions => {
                        Err(tonic::Status::resource_exhausted(
                            "this option has the most versions it can have",
                        ))
                    },
                }
            },
        )
        .await
    }
}
