pub(crate) const MESSAGE_BYTES_MAX: usize = 8 * 1024 * 1024;

const TRANSACTIONS_PER_EVIDENCE: u16 = 3;
const VERIFY_READS_MAX: u16 = database::queries::analyses::INSIGHTS_PER_ANALYSIS_MAX
    * database::queries::analyses::EVIDENCE_PER_INSIGHT_MAX
    * TRANSACTIONS_PER_EVIDENCE;

const QUOTES_READS_MAX: u16 = 1 + features::analyses::quotes::LOG_FEEDS_MAX;

const _: () = assert!(database::queries::analyses::PROPOSALS_PER_ANALYSIS_MAX <= VERIFY_READS_MAX);

pub(crate) struct Analyst {
    pub(crate) state: crate::state::AppState,
}

pub(crate) struct ProjectAnalysis {
    pub(crate) state: crate::state::AppState,
}

const fn proto_kind(kind: database::types::analyses::AnalysisKind) -> crate::proto::AnalysisKind {
    match kind {
        database::types::analyses::AnalysisKind::Observe => crate::proto::AnalysisKind::Observe,
        database::types::analyses::AnalysisKind::Investigate => {
            crate::proto::AnalysisKind::Investigate
        },
        database::types::analyses::AnalysisKind::Suggest => crate::proto::AnalysisKind::Suggest,
        database::types::analyses::AnalysisKind::Revise => crate::proto::AnalysisKind::Revise,
    }
}

pub(super) const fn proto_trigger(
    trigger: database::types::analyses::AnalysisTrigger,
) -> crate::proto::AnalysisTrigger {
    match trigger {
        database::types::analyses::AnalysisTrigger::Manual => crate::proto::AnalysisTrigger::Manual,
        database::types::analyses::AnalysisTrigger::Finding => {
            crate::proto::AnalysisTrigger::Finding
        },
        database::types::analyses::AnalysisTrigger::Daily => crate::proto::AnalysisTrigger::Daily,
        database::types::analyses::AnalysisTrigger::Cadence => {
            crate::proto::AnalysisTrigger::Cadence
        },
    }
}

pub(super) const fn proto_state(
    state: database::types::analyses::AnalysisState,
) -> crate::proto::AnalysisState {
    match state {
        database::types::analyses::AnalysisState::Queued => crate::proto::AnalysisState::Queued,
        database::types::analyses::AnalysisState::Leased => crate::proto::AnalysisState::Leased,
        database::types::analyses::AnalysisState::Verifying => {
            crate::proto::AnalysisState::Verifying
        },
        database::types::analyses::AnalysisState::Completed => {
            crate::proto::AnalysisState::Completed
        },
        database::types::analyses::AnalysisState::Failed => crate::proto::AnalysisState::Failed,
        database::types::analyses::AnalysisState::Cancelled => {
            crate::proto::AnalysisState::Cancelled
        },
    }
}

pub(super) const fn proto_failure(
    failure: database::types::analyses::AnalysisFailure,
) -> crate::proto::AnalysisFailure {
    match failure {
        database::types::analyses::AnalysisFailure::InvalidResult => {
            crate::proto::AnalysisFailure::InvalidResult
        },
        database::types::analyses::AnalysisFailure::HarnessError => {
            crate::proto::AnalysisFailure::HarnessError
        },
        database::types::analyses::AnalysisFailure::Timeout => {
            crate::proto::AnalysisFailure::Timeout
        },
        database::types::analyses::AnalysisFailure::LeaseExpired => {
            crate::proto::AnalysisFailure::LeaseExpired
        },
        database::types::analyses::AnalysisFailure::VerificationUnavailable => {
            crate::proto::AnalysisFailure::VerificationUnavailable
        },
        database::types::analyses::AnalysisFailure::PageUnreadable => {
            crate::proto::AnalysisFailure::PageUnreadable
        },
    }
}

const fn proto_rejection(
    reason: database::types::analyses::AnalysisRejection,
) -> crate::proto::AnalysisRejectionReason {
    match reason {
        database::types::analyses::AnalysisRejection::Invalid => {
            crate::proto::AnalysisRejectionReason::Invalid
        },
        database::types::analyses::AnalysisRejection::CitesNothing => {
            crate::proto::AnalysisRejectionReason::CitesNothing
        },
        database::types::analyses::AnalysisRejection::UnknownResult => {
            crate::proto::AnalysisRejectionReason::UnknownResult
        },
        database::types::analyses::AnalysisRejection::ValueNotReproduced => {
            crate::proto::AnalysisRejectionReason::ValueNotReproduced
        },
        database::types::analyses::AnalysisRejection::Duplicate => {
            crate::proto::AnalysisRejectionReason::Duplicate
        },
        database::types::analyses::AnalysisRejection::OutOfScope => {
            crate::proto::AnalysisRejectionReason::OutOfScope
        },
        database::types::analyses::AnalysisRejection::NoData => {
            crate::proto::AnalysisRejectionReason::NoData
        },
        database::types::analyses::AnalysisRejection::AlwaysFiring => {
            crate::proto::AnalysisRejectionReason::AlwaysFiring
        },
        database::types::analyses::AnalysisRejection::TooMany => {
            crate::proto::AnalysisRejectionReason::TooMany
        },
        database::types::analyses::AnalysisRejection::LacksTemplateEvidence => {
            crate::proto::AnalysisRejectionReason::LacksTemplateEvidence
        },
    }
}

const fn proto_spent(
    spent: Option<features::analyses::Spent>,
) -> crate::proto::AnalysisSpentBudget {
    match spent {
        None | Some(features::analyses::Spent::Finding) => {
            crate::proto::AnalysisSpentBudget::Unspecified
        },
        Some(features::analyses::Spent::Day) => crate::proto::AnalysisSpentBudget::Day,
        Some(features::analyses::Spent::Project) => crate::proto::AnalysisSpentBudget::Project,
    }
}

pub(super) fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or_else(|_| unreachable!("{value} isn't negative"))
}

pub(super) fn tokens(value: database::types::NonNegativeBigint) -> u64 {
    u64::try_from(*value).unwrap_or_else(|_| unreachable!("{} isn't negative", *value))
}

pub(super) fn proto_rejected(
    rejection: &database::queries::analyses::Rejection,
) -> crate::proto::AnalysisRejection {
    let item = match rejection.item {
        database::types::analyses::AnalysisItem::Probe => crate::proto::AnalysisItem::Probe,
        database::types::analyses::AnalysisItem::Insight => crate::proto::AnalysisItem::Insight,
        database::types::analyses::AnalysisItem::Suggestion => {
            crate::proto::AnalysisItem::Suggestion
        },
    };
    crate::proto::AnalysisRejection {
        item: item.into(),
        title: rejection.title.as_str().to_owned(),
        reason: proto_rejection(rejection.reason).into(),
    }
}

fn proto_analysis(
    analysis: &database::queries::analyses::Analysis,
    results: &database::queries::analyses::Results,
) -> crate::proto::Analysis {
    let id = analysis.id;
    let around = crate::grpc::reviews::Around {
        harness: analysis.harness.as_ref(),
        model: analysis.model.as_ref(),
        ..crate::grpc::reviews::Around::default()
    };
    crate::proto::Analysis {
        public_id: analysis.public_id.to_string(),
        kind: proto_kind(analysis.kind).into(),
        trigger: proto_trigger(analysis.trigger).into(),
        state: proto_state(analysis.state).into(),
        finding_fingerprint: analysis
            .finding_fingerprint
            .as_ref()
            .map(|fingerprint| fingerprint.as_str().to_owned()),
        attempts: unsigned((*analysis.attempts).into()),
        attempts_max: unsigned(database::types::analyses::ATTEMPTS_MAX.into()),
        harness: analysis.harness.as_ref().map(|harness| harness.as_str().to_owned()),
        model: analysis.model.as_ref().map(|model| model.as_str().to_owned()),
        input_tokens: tokens(analysis.input_tokens),
        output_tokens: tokens(analysis.output_tokens),
        last_failure: analysis
            .last_failure
            .map_or(crate::proto::AnalysisFailure::Unspecified, proto_failure)
            .into(),
        summary: analysis.summary.as_ref().map(|summary| summary.as_str().to_owned()),
        requested_at: Some(crate::grpc::timestamp(analysis.requested_at)),
        finished_at: analysis.finished_at.map(crate::grpc::timestamp),
        proposed_probes: results
            .proposals
            .iter()
            .filter(|proposal| proposal.analysis_id == id)
            .map(|proposal| crate::grpc::reviews::proto_proposal(proposal, None, &[]))
            .collect(),
        insights: results
            .insights
            .iter()
            .filter(|cited| cited.insight.analysis_id == id)
            .map(|cited| crate::grpc::reviews::proto_insight(cited, around))
            .collect(),
        rejections: results
            .rejections
            .iter()
            .filter(|rejection| rejection.analysis_id == id)
            .map(proto_rejected)
            .collect(),
    }
}

pub(super) fn invalid(field: &'static str, error: impl std::fmt::Display) -> tonic::Status {
    tonic::Status::invalid_argument(format!("{field}: {error}"))
}

fn parse_count(
    field: &'static str,
    raw: u64,
) -> Result<database::types::NonNegativeBigint, tonic::Status> {
    i64::try_from(raw)
        .ok()
        .and_then(|raw| database::types::NonNegativeBigint::try_from(raw).ok())
        .ok_or_else(|| invalid(field, "is too large"))
}

fn parse_usage(
    raw: crate::grpc::whole::public::HarnessUsage,
) -> Result<database::queries::analyses::Usage, tonic::Status> {
    Ok(database::queries::analyses::Usage {
        harness: raw.harness.try_into().map_err(|error| invalid("usage.harness", error))?,
        model: raw
            .model
            .map(TryInto::try_into)
            .transpose()
            .map_err(|error: database::types::DomainTextError| invalid("usage.model", error))?,
        input_tokens: parse_count("usage.input_tokens", raw.input_tokens)?,
        output_tokens: parse_count("usage.output_tokens", raw.output_tokens)?,
        cost_microusd: raw
            .cost_microusd
            .map(|cost| parse_count("usage.cost_microusd", cost))
            .transpose()?,
    })
}

pub(super) fn proto_tour(tour: &database::types::loops::Tour) -> Vec<crate::proto::TourPage> {
    tour.pages()
        .iter()
        .map(|page| crate::proto::TourPage {
            url: page.url.as_str().to_owned(),
            label: page.label.as_str().to_owned(),
            is_competitor: page.is_competitor,
        })
        .collect()
}

fn proto_subject(subject: features::designs::Subject) -> crate::proto::DesignSubject {
    let subject = match subject {
        features::designs::Subject::Page(url) => {
            crate::proto::design_subject::Subject::PageUrl(url.into_string())
        },
        features::designs::Subject::Tour(tour) => {
            crate::proto::design_subject::Subject::Tour(crate::proto::Tour {
                pages: proto_tour(&tour),
            })
        },
        features::designs::Subject::Draft { html, css } => {
            crate::proto::design_subject::Subject::Draft(crate::proto::DesignDraft {
                html: html.into_string(),
                css: css.into_string(),
            })
        },
    };
    crate::proto::DesignSubject { subject: Some(subject) }
}

pub(super) fn parse_viewport(
    raw: crate::proto::DesignViewport,
) -> Result<database::types::design::DesignViewport, tonic::Status> {
    match raw {
        crate::proto::DesignViewport::Desktop => {
            Ok(database::types::design::DesignViewport::Desktop)
        },
        crate::proto::DesignViewport::Mobile => Ok(database::types::design::DesignViewport::Mobile),
        crate::proto::DesignViewport::Unspecified => Err(invalid("viewport", "must be given")),
    }
}

fn parse_length(raw: u32) -> Result<database::types::PositiveSmallint, tonic::Status> {
    i16::try_from(raw)
        .ok()
        .and_then(|raw| raw.try_into().ok())
        .ok_or_else(|| invalid("rendering.screens", "a side must be from 1 to 32767 pixels"))
}

fn parse_screens(
    raw: Vec<crate::grpc::whole::public::RenderedScreen>,
) -> Result<Vec<database::queries::designs::NewScreen>, tonic::Status> {
    let screens = parse_images(raw)?;
    if !features::designs::is_at_each_size(&screens) {
        return Err(invalid("rendering.screens", "must have one screen of each viewport"));
    }
    Ok(screens)
}

fn parse_images(
    raw: Vec<crate::grpc::whole::public::RenderedScreen>,
) -> Result<Vec<database::queries::designs::NewScreen>, tonic::Status> {
    let mut screens = Vec::with_capacity(raw.len());
    for screen in raw {
        screens.push(database::queries::designs::NewScreen {
            viewport: parse_viewport(screen.viewport)?,
            width: parse_length(screen.width)?,
            height: parse_length(screen.height)?,
            image: screen
                .image_webp
                .try_into()
                .map_err(|error| invalid("rendering.screens", error))?,
        });
    }
    Ok(screens)
}

fn parse_rendering(
    raw: crate::grpc::whole::public::DesignRendering,
) -> Result<features::designs::Rendering, tonic::Status> {
    let page = match raw.page {
        None => None,
        Some(page) => Some(features::designs::Page {
            system: features::designs::System::parse(&page.facts_json)
                .map_err(|error| invalid("rendering.page", error))?,
            screens: parse_screens(page.screens)?,
        }),
    };
    let mut variants = Vec::with_capacity(raw.variants.len());
    for variant in raw.variants {
        variants.push(features::designs::Rendered {
            findings: features::designs::parse_findings(&variant.findings_json)
                .map_err(|error| invalid("rendering.variants", error))?,
            screens: parse_screens(variant.screens)?,
        });
    }
    if raw.visited.len() > database::types::loops::TOUR_PAGES_MAX {
        return Err(invalid("rendering.visited", "a tour has at most 8 pages"));
    }
    let mut visited = Vec::with_capacity(raw.visited.len());
    for page in raw.visited {
        let index = usize::try_from(page.page).unwrap_or(usize::MAX);
        let screens = parse_images(page.screens)?;
        visited.push(
            features::tours::Visited::parse(index, &page.facts_json, screens)
                .map_err(|error| invalid("rendering.visited", error))?,
        );
    }
    Ok(features::designs::Rendering { page, variants, visited })
}

fn token_status(error: &features::analyses::Error) -> tonic::Status {
    match error {
        features::analyses::Error::Database(error) => crate::grpc::database_status(error),
        features::analyses::Error::Random(error) => {
            tracing::error!(%error, "token randomness error");
            tonic::Status::internal("internal error")
        },
    }
}

impl Analyst {
    async fn authenticate(
        &self,
        metadata: &tonic::metadata::MetadataMap,
    ) -> Result<database::types::AnalystId, tonic::Status> {
        let token = crate::grpc::ci::extract_bearer_token(metadata)?;
        let authenticated = features::analyses::authenticate(&self.state.database, token)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match authenticated {
            features::analyses::AuthenticateOutcome::Authenticated(analyst) => Ok(analyst.id),
            features::analyses::AuthenticateOutcome::InvalidToken => {
                Err(tonic::Status::unauthenticated("invalid or revoked analyst bearer token"))
            },
        }
    }

    async fn claim(
        &self,
        metadata: &tonic::metadata::MetadataMap,
        raw: &crate::grpc::whole::public::AnalysisClaim,
    ) -> Result<features::analyses::Claim, tonic::Status> {
        let analyst_id = self.authenticate(metadata).await?;
        let attempt = i16::try_from(raw.attempt)
            .ok()
            .and_then(|attempt| database::types::NonNegativeSmallint::try_from(attempt).ok())
            .ok_or_else(|| invalid("claim.attempt", "is too large"))?;
        Ok(features::analyses::Claim {
            analyst_id,
            analysis: crate::grpc::domain::parse_uuid("claim.analysis_id", &raw.analysis_id)?,
            attempt,
        })
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::AnalystService for Analyst {
    const PAIR_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LEASE_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const RENEW_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const COMPLETE_TRANSACTIONS: database::Budget =
        database::Budget::of(4 + QUOTES_READS_MAX + VERIFY_READS_MAX);
    const FAIL_TRANSACTIONS: database::Budget = database::Budget::of(2);
    const RELEASE_TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn pair(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AnalystServicePairRequest>,
    ) -> Result<tonic::Response<crate::proto::AnalystServicePairResponse>, tonic::Status> {
        let pairing_token = zeroize::Zeroizing::new(request.into_inner().pairing_token);
        let paired = features::analyses::pair(&self.state.database, &pairing_token)
            .await
            .map_err(|error| token_status(&error))?;
        match paired {
            features::analyses::PairOutcome::Paired { analyst, bearer_token } => {
                tracing::info!(analyst = analyst.name.as_str(), "paired an analyst");
                Ok(tonic::Response::new(crate::proto::AnalystServicePairResponse {
                    name: analyst.name.into_string(),
                    bearer_token: bearer_token.as_str().to_owned(),
                }))
            },
            features::analyses::PairOutcome::InvalidToken => {
                Err(tonic::Status::unauthenticated("invalid, used or expired pairing token"))
            },
        }
    }

    async fn lease(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AnalystServiceLeaseRequest>,
    ) -> Result<tonic::Response<crate::proto::AnalystServiceLeaseResponse>, tonic::Status> {
        let analyst_id = self.authenticate(request.metadata()).await?;
        let asked = request.into_inner();
        let renders = match (asked.renders_pages, asked.tours_pages) {
            (_, true) => database::queries::analyses::Renders::Tours,
            (true, false) => database::queries::analyses::Renders::Pages,
            (false, false) => database::queries::analyses::Renders::Nothing,
        };
        let leased = features::analyses::lease(&self.state.database, analyst_id, renders)
            .await
            .map_err(|error| token_status(&error))?;
        let assignment = match leased {
            features::analyses::LeaseOutcome::QueueEmpty => None,
            features::analyses::LeaseOutcome::Leased(assignment) => {
                let analysis = &assignment.analysis;
                tracing::info!(
                    analysis = %*analysis.public_id,
                    project = assignment.project_slug.as_str(),
                    kind = analysis.kind.label(),
                    attempt = *analysis.attempts,
                    "leased an analysis"
                );
                Some(crate::proto::AnalysisAssignment {
                    claim: Some(crate::proto::AnalysisClaim {
                        analysis_id: analysis.public_id.to_string(),
                        attempt: unsigned((*analysis.attempts).into()),
                    }),
                    kind: proto_kind(analysis.kind).into(),
                    project_slug: assignment.project_slug.as_str().to_owned(),
                    prompt: assignment.prompt,
                    result_schema_json: assignment.schema.to_string(),
                    mcp_token: assignment.mcp_token.as_str().to_owned(),
                    turns_max: features::analyses::TURNS_MAX,
                    renew_every_seconds: seconds(features::analyses::RENEW_EVERY),
                    run_seconds_max: seconds(features::analyses::RUN_MAX - REPORT_MARGIN),
                    design: assignment.subject.map(proto_subject),
                })
            },
        };
        Ok(tonic::Response::new(crate::proto::AnalystServiceLeaseResponse { assignment }))
    }

    async fn renew(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AnalystServiceRenewRequest>,
    ) -> Result<tonic::Response<crate::proto::AnalystServiceRenewResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let claim = self.claim(&metadata, &req.claim).await?;
        let renewed = features::analyses::renew(&self.state.database, claim)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::AnalystServiceRenewResponse {
            held: renewed == features::analyses::RenewOutcome::Renewed,
        }))
    }

    async fn complete(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AnalystServiceCompleteRequest>,
    ) -> Result<tonic::Response<crate::proto::AnalystServiceCompleteResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let claim = self.claim(&metadata, &req.claim).await?;
        let usage = parse_usage(req.usage)?;
        let rendering = req.rendering.map(parse_rendering).transpose()?.unwrap_or_default();
        let Some(reader) = self.state.signal_reader.as_deref() else {
            return Err(tonic::Status::unavailable("this server reads no signals"));
        };
        let garimpo = features::signals::Garimpo {
            pool: &self.state.database,
            cipher: &self.state.cipher,
            reader,
        };
        let integrations =
            self.state.integrations.as_ref().map(|source| source.on(&self.state.database));
        let sources = features::analyses::verify::Sources { garimpo, integrations };
        let outcome =
            features::analyses::complete(sources, claim, usage, req.result_json, rendering)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        let (held, state) = ended(outcome);
        Ok(tonic::Response::new(crate::proto::AnalystServiceCompleteResponse { held, state }))
    }

    async fn fail(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AnalystServiceFailRequest>,
    ) -> Result<tonic::Response<crate::proto::AnalystServiceFailResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let claim = self.claim(&metadata, &req.claim).await?;
        let failure = match req.failure {
            crate::proto::AnalysisFailure::InvalidResult => {
                database::types::analyses::AnalysisFailure::InvalidResult
            },
            crate::proto::AnalysisFailure::HarnessError => {
                database::types::analyses::AnalysisFailure::HarnessError
            },
            crate::proto::AnalysisFailure::Timeout => {
                database::types::analyses::AnalysisFailure::Timeout
            },
            crate::proto::AnalysisFailure::PageUnreadable => {
                database::types::analyses::AnalysisFailure::PageUnreadable
            },
            crate::proto::AnalysisFailure::Unspecified
            | crate::proto::AnalysisFailure::LeaseExpired
            | crate::proto::AnalysisFailure::VerificationUnavailable => {
                return Err(invalid("failure", "isn't one that an analyst reports"));
            },
        };
        let usage = req.usage.map(parse_usage).transpose()?;
        let why = database::queries::analyses::Return::Failed(failure);
        let outcome = features::analyses::give_back(&self.state.database, claim, why, usage)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let (held, state) = ended(outcome);
        Ok(tonic::Response::new(crate::proto::AnalystServiceFailResponse { held, state }))
    }

    async fn release(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AnalystServiceReleaseRequest>,
    ) -> Result<tonic::Response<crate::proto::AnalystServiceReleaseResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let claim = self.claim(&metadata, &req.claim).await?;
        let why = database::queries::analyses::Return::Unused;
        let outcome = features::analyses::give_back(&self.state.database, claim, why, None)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let (held, _) = ended(outcome);
        Ok(tonic::Response::new(crate::proto::AnalystServiceReleaseResponse { held }))
    }
}

const REPORT_MARGIN: time::Duration = time::Duration::seconds(30);

const _: () = assert!(features::analyses::RUN_MAX.whole_seconds() > REPORT_MARGIN.whole_seconds());

fn seconds(duration: time::Duration) -> u32 {
    u32::try_from(duration.whole_seconds())
        .unwrap_or_else(|_| unreachable!("a run lasts minutes: {duration}"))
}

fn ended(outcome: features::analyses::EndOutcome) -> (bool, i32) {
    match outcome {
        features::analyses::EndOutcome::Ended(state) => (true, proto_state(state).into()),
        features::analyses::EndOutcome::NotHeld => {
            (false, crate::proto::AnalysisState::Unspecified.into())
        },
    }
}

fn project_not_found() -> tonic::Status {
    tonic::Status::not_found("project not found")
}

fn no_mapping() -> tonic::Status {
    tonic::Status::failed_precondition(
        "map the project to its services first: an analyst only reads a mapped project",
    )
}

fn parse_project(raw: &str) -> Result<features::observability::ProjectLookup, tonic::Status> {
    let public_id = crate::grpc::domain::parse_uuid("project_public_id", raw)?;
    Ok(features::observability::ProjectLookup::PublicId(public_id))
}

fn parse_ask(
    kind: crate::proto::AnalysisKind,
    finding: Option<String>,
) -> Result<database::queries::analyses::Ask, tonic::Status> {
    match (kind, finding) {
        (crate::proto::AnalysisKind::Observe, None) => {
            Ok(database::queries::analyses::Ask::Observe)
        },
        (crate::proto::AnalysisKind::Investigate, None) => {
            Ok(database::queries::analyses::Ask::Review)
        },
        (crate::proto::AnalysisKind::Investigate, Some(raw)) => raw
            .parse()
            .map(database::queries::analyses::Ask::Explain)
            .map_err(|error| invalid("finding_fingerprint", error)),
        (crate::proto::AnalysisKind::Observe, Some(_)) => {
            Err(invalid("finding_fingerprint", "only an investigation explains a finding"))
        },
        (crate::proto::AnalysisKind::Suggest | crate::proto::AnalysisKind::Revise, _) => {
            Err(invalid("kind", "is run by a loop"))
        },
        (crate::proto::AnalysisKind::Unspecified, _) => Err(invalid("kind", "must be given")),
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::ProjectAnalysisService for ProjectAnalysis {
    const LIST_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const SET_ANALYSIS_ENABLED_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const REQUEST_ANALYSIS_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const TRY_PROBE_TRANSACTIONS: database::Budget = database::Budget::of(5);
    const ACCEPT_PROBE_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const REJECT_PROBE_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const GET_ANALYST_INSIGHT_TRANSACTIONS: database::Budget = database::Budget::of(3);
    const FILE_ANALYST_INSIGHT_TRANSACTIONS: database::Budget = database::Budget::of(5);
    const DISMISS_ANALYST_INSIGHT_TRANSACTIONS: database::Budget = database::Budget::of(3);

    async fn list(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ProjectAnalysisServiceListRequest>,
    ) -> Result<tonic::Response<crate::proto::ProjectAnalysisServiceListResponse>, tonic::Status>
    {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let req = request.into_inner();
        let lookup = parse_project(&req.project_public_id)?;
        let limit =
            crate::grpc::domain::parse_limit(req.limit, database::queries::analyses::LISTED_MAX)?;
        let outcome = features::analyses::overview(&self.state.database, lookup, limit)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let features::analyses::OverviewOutcome::Found(overview) = outcome else {
            return Err(project_not_found());
        };
        let budgets = overview.budgets;
        Ok(tonic::Response::new(crate::proto::ProjectAnalysisServiceListResponse {
            enabled: overview.enabled_at.is_some(),
            budgets: Some(crate::proto::AnalysisBudgets {
                used_today: budgets.used_today,
                per_day_max: features::analyses::PER_DAY_MAX,
                used_today_by_project: budgets.used_today_by_project,
                per_project_per_day_max: features::analyses::PER_PROJECT_PER_DAY_MAX,
                resets_at: Some(crate::grpc::timestamp(budgets.resets_at)),
                spent: proto_spent(budgets.spent()).into(),
            }),
            analyses: overview
                .analyses
                .iter()
                .map(|analysis| proto_analysis(analysis, &overview.results))
                .collect(),
            open_probes: overview
                .proposals
                .iter()
                .map(|charted| {
                    let points = charted.points_json.as_ref();
                    crate::grpc::reviews::proto_proposal(&charted.proposal, points, &overview.links)
                })
                .collect(),
            insights: overview
                .insights
                .iter()
                .map(|ranked| {
                    let around = crate::grpc::reviews::Around {
                        links: &overview.links,
                        similar_dismissed: ranked.similar_dismissed,
                        ..crate::grpc::reviews::Around::default()
                    };
                    crate::grpc::reviews::proto_insight(&ranked.cited, around)
                })
                .collect(),
            runner_online: overview.runner_is_online(),
            runner_last_seen_at: overview.runner_last_seen_at.map(crate::grpc::timestamp),
        }))
    }

    async fn set_analysis_enabled(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetAnalysisEnabledRequest>,
    ) -> Result<tonic::Response<crate::proto::SetAnalysisEnabledResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "project_public_id": req.project_public_id,
            "enabled": req.enabled,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::PROJECT_ANALYSIS_SERVICE,
            "SetAnalysisEnabled",
            &audit_body,
            || async {
                let lookup = parse_project(&req.project_public_id)?;
                let outcome =
                    features::analyses::set_enabled(&self.state.database, lookup, req.enabled)
                        .await
                        .map_err(|error| crate::grpc::database_status(&error))?;
                match outcome {
                    features::analyses::SetEnabledOutcome::Enabled => {
                        Ok(crate::proto::SetAnalysisEnabledResponse { enabled: true, cancelled: 0 })
                    },
                    features::analyses::SetEnabledOutcome::Disabled { cancelled } => {
                        Ok(crate::proto::SetAnalysisEnabledResponse {
                            enabled: false,
                            cancelled: u32::try_from(cancelled).unwrap_or(u32::MAX),
                        })
                    },
                    features::analyses::SetEnabledOutcome::ProjectNotFound => {
                        Err(project_not_found())
                    },
                    features::analyses::SetEnabledOutcome::NoMapping => Err(no_mapping()),
                }
            },
        )
        .await
    }

    async fn request_analysis(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RequestAnalysisRequest>,
    ) -> Result<tonic::Response<crate::proto::RequestAnalysisResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "project_public_id": req.project_public_id,
            "kind": req.kind.as_str_name(),
            "finding_fingerprint": req.finding_fingerprint,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::PROJECT_ANALYSIS_SERVICE,
            "RequestAnalysis",
            &audit_body,
            || async {
                let lookup = parse_project(&req.project_public_id)?;
                let ask = parse_ask(req.kind, req.finding_fingerprint)?;
                let outcome = features::analyses::request(&self.state.database, lookup, ask)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                let answer = |analysis: &database::queries::analyses::Analysis, already_open| {
                    Ok(crate::proto::RequestAnalysisResponse {
                        analysis_public_id: analysis.public_id.to_string(),
                        already_open,
                    })
                };
                match outcome {
                    features::analyses::RequestOutcome::Queued(analysis) => {
                        answer(&analysis, false)
                    },
                    features::analyses::RequestOutcome::AlreadyOpen(analysis) => {
                        answer(&analysis, true)
                    },
                    features::analyses::RequestOutcome::ProjectNotFound => Err(project_not_found()),
                    features::analyses::RequestOutcome::ProjectDisabled => {
                        Err(tonic::Status::failed_precondition("project is disabled"))
                    },
                    features::analyses::RequestOutcome::FindingNotFound => {
                        Err(tonic::Status::not_found("the project has no such finding"))
                    },
                    features::analyses::RequestOutcome::NotEnabled => {
                        Err(tonic::Status::failed_precondition("analysis is off for this project"))
                    },
                    features::analyses::RequestOutcome::NoMapping => Err(no_mapping()),
                    features::analyses::RequestOutcome::BudgetSpent(spent) => {
                        Err(tonic::Status::resource_exhausted(budget_message(spent)))
                    },
                }
            },
        )
        .await
    }

    async fn try_probe(
        &self,
        request: tonic::Request<crate::grpc::whole::public::TryProbeRequest>,
    ) -> Result<tonic::Response<crate::proto::TryProbeResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "proposal_public_id": req.proposal_public_id,
            "query": req.query,
            "threshold": crate::grpc::observability::threshold_audit(req.threshold.as_ref()),
            "window_seconds": req.window_seconds,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::PROJECT_ANALYSIS_SERVICE,
            "TryProbe",
            &audit_body,
            || async {
                let id =
                    crate::grpc::domain::parse_uuid("proposal_public_id", &req.proposal_public_id)?;
                let edited = crate::grpc::reviews::parse_edited(
                    &req.query,
                    req.threshold,
                    req.window_seconds,
                )?;
                let Some(reader) = self.state.signal_reader.as_deref() else {
                    return Err(tonic::Status::unavailable("this server reads no signals"));
                };
                let garimpo = features::signals::Garimpo {
                    pool: &self.state.database,
                    cipher: &self.state.cipher,
                    reader,
                };
                let outcome = features::analyses::review::try_probe(garimpo, id, edited)
                    .await
                    .map_err(|error| crate::grpc::database_status(&error))?;
                crate::grpc::reviews::tried(outcome)
            },
        )
        .await
    }

    async fn accept_probe(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AcceptProbeRequest>,
    ) -> Result<tonic::Response<crate::proto::AcceptProbeResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "proposal_public_id": req.proposal_public_id,
            "name": req.name,
            "query": req.query,
            "threshold": crate::grpc::observability::threshold_audit(req.threshold.as_ref()),
            "window_seconds": req.window_seconds,
            "severity": req.severity.as_str_name(),
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::PROJECT_ANALYSIS_SERVICE,
            "AcceptProbe",
            &audit_body,
            || async {
                let id =
                    crate::grpc::domain::parse_uuid("proposal_public_id", &req.proposal_public_id)?;
                let name: database::types::sentinel::SentinelProbeName =
                    req.name.trim().parse().map_err(|error| invalid("name", error))?;
                let severity = crate::grpc::observability::parse_severity(req.severity)?;
                let edited = crate::grpc::reviews::parse_edited(
                    &req.query,
                    req.threshold,
                    req.window_seconds,
                )?;
                let outcome = features::analyses::review::accept_probe(
                    &self.state.database,
                    id,
                    name,
                    severity,
                    edited,
                )
                .await
                .map_err(|error| crate::grpc::reviews::accept_error(&error))?;
                crate::grpc::reviews::accepted(outcome)
            },
        )
        .await
    }

    async fn reject_probe(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RejectProbeRequest>,
    ) -> Result<tonic::Response<crate::proto::RejectProbeResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "proposal_public_id": req.proposal_public_id,
            "reason": req.reason,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::PROJECT_ANALYSIS_SERVICE,
            "RejectProbe",
            &audit_body,
            || async {
                let id =
                    crate::grpc::domain::parse_uuid("proposal_public_id", &req.proposal_public_id)?;
                let reason = crate::grpc::reviews::prose("reason", &req.reason)?;
                let outcome =
                    features::analyses::review::reject_probe(&self.state.database, id, reason)
                        .await
                        .map_err(|error| crate::grpc::database_status(&error))?;
                crate::grpc::reviews::rejected(outcome)
            },
        )
        .await
    }

    async fn get_analyst_insight(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetAnalystInsightRequest>,
    ) -> Result<tonic::Response<crate::proto::GetAnalystInsightResponse>, tonic::Status> {
        crate::grpc::audited::authorize(&self.state, request.metadata()).await?;
        let id = request.into_inner().insight_public_id;
        let id = crate::grpc::domain::parse_uuid("insight_public_id", &id)?;
        let outcome = features::analyses::review::insight(&self.state.database, id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        let features::analyses::review::InsightOutcome::Found {
            detail,
            similar_dismissed,
            links,
            at,
        } = outcome
        else {
            return Err(crate::grpc::reviews::insight_not_found());
        };
        let opener = self.state.issue_opener.as_deref();
        let base_url = opener
            .and_then(features::insights::IssueOpener::details_base_url)
            .map(|base| base.trim_end_matches('/'));
        let shown = crate::grpc::reviews::Shown {
            detail: &detail,
            similar_dismissed,
            links: &links,
            at,
            base_url,
            can_file: opener.is_some(),
        };
        Ok(tonic::Response::new(crate::grpc::reviews::proto_detail(&shown)))
    }

    async fn file_analyst_insight(
        &self,
        request: tonic::Request<crate::grpc::whole::public::FileAnalystInsightRequest>,
    ) -> Result<tonic::Response<crate::proto::FileAnalystInsightResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "insight_public_id": req.insight_public_id,
            "option": req.option,
            "issue_title": req.issue_title,
            "issue_body": req.issue_body,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::PROJECT_ANALYSIS_SERVICE,
            "FileAnalystInsight",
            &audit_body,
            || async {
                let id =
                    crate::grpc::domain::parse_uuid("insight_public_id", &req.insight_public_id)?;
                let option = req
                    .option
                    .map(usize::try_from)
                    .transpose()
                    .map_err(|error| invalid("option", error))?;
                let draft = features::loops::brief::Draft::parse(&req.issue_title, &req.issue_body)
                    .map_err(|error| invalid("issue", error))?;
                let opener = self.state.issue_opener.as_deref();
                let outcome = features::analyses::review::file(
                    &self.state.database,
                    opener,
                    id,
                    option,
                    &draft,
                )
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
                crate::grpc::reviews::filed(outcome)
            },
        )
        .await
    }

    async fn dismiss_analyst_insight(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DismissAnalystInsightRequest>,
    ) -> Result<tonic::Response<crate::proto::DismissAnalystInsightResponse>, tonic::Status> {
        let (metadata, _, req) = request.into_parts();
        let audit_body = serde_json::json!({
            "insight_public_id": req.insight_public_id,
            "dismissal": req.dismissal.as_str_name(),
            "note": req.note,
        });
        crate::grpc::audited::write(
            &self.state,
            &metadata,
            database::queries::admin_logs::PROJECT_ANALYSIS_SERVICE,
            "DismissAnalystInsight",
            &audit_body,
            || async {
                let id =
                    crate::grpc::domain::parse_uuid("insight_public_id", &req.insight_public_id)?;
                let (dismissal, note) =
                    crate::grpc::reviews::parse_dismiss(req.dismissal, req.note.as_deref())?;
                let outcome =
                    features::analyses::review::dismiss(&self.state.database, id, dismissal, note)
                        .await
                        .map_err(|error| crate::grpc::database_status(&error))?;
                crate::grpc::reviews::dismissed(outcome)
            },
        )
        .await
    }
}

pub(super) fn budget_message(spent: features::analyses::Spent) -> String {
    match spent {
        features::analyses::Spent::Day => format!(
            "all projects together used today's {} analyses: more at 00:00 UTC",
            features::analyses::PER_DAY_MAX
        ),
        features::analyses::Spent::Project => format!(
            "this project used its {} analyses of today: more at 00:00 UTC",
            features::analyses::PER_PROJECT_PER_DAY_MAX
        ),
        features::analyses::Spent::Finding => format!(
            "this finding was analyzed {} times in the last {} days",
            features::analyses::PER_FINDING_MAX,
            features::analyses::FINDING_BUDGET_DAYS
        ),
    }
}
