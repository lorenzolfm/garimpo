pub mod answer;
pub mod ask;
pub mod context_files;
pub mod issue;
pub mod quotes;
pub mod reflect;
pub mod review;
pub mod verify;

pub const LEASE: time::Duration = time::Duration::seconds(60);
pub const RENEW_EVERY: time::Duration = time::Duration::seconds(20);
pub const RUN_MAX: time::Duration = time::Duration::minutes(20);
pub const VERIFY_MAX: std::time::Duration = std::time::Duration::from_mins(5);
pub const VERIFY_LEASE: time::Duration = time::Duration::minutes(7);
pub const RUNNER_IS_ONLINE_FOR: time::Duration = time::Duration::minutes(10);
pub const TURNS_MAX: u32 = 40;
pub const PER_DAY_MAX: u32 = 20;
pub const PER_PROJECT_PER_DAY_MAX: u32 = 5;
pub const PER_FINDING_MAX: u32 = 2;
pub const FINDING_BUDGET_DAYS: i64 = 7;
pub const FINDING_IS_NEW_FOR: time::Duration = time::Duration::hours(24);

const TOKEN_OUTLIVES_RUN_BY: time::Duration = time::Duration::minutes(1);
const EXPIRED_AT_ONCE_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(32).unwrap();
const NEW_FINDINGS_PER_PROJECT_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(5).unwrap();
const BEARER_PREFIX: &str = "gana_";
const PAIRING_PREFIX: &str = "gapr_";
const BEARER_TOKEN_PREFIX: crate::mcp_tokens::TokenPrefix =
    crate::mcp_tokens::TokenPrefix::new(BEARER_PREFIX);
const PAIRING_TOKEN_PREFIX: crate::mcp_tokens::TokenPrefix =
    crate::mcp_tokens::TokenPrefix::new(PAIRING_PREFIX);
const TOKEN_BYTES_MAX: usize = 256;

const _: () = assert!(VERIFY_LEASE.whole_seconds() < RUNNER_IS_ONLINE_FOR.whole_seconds());
const _: () = assert!(RENEW_EVERY.whole_seconds() * 2 < LEASE.whole_seconds());
const _: () = assert!(LEASE.whole_seconds() < RUN_MAX.whole_seconds());
const _: () = assert!(VERIFY_MAX.as_secs() < VERIFY_LEASE.whole_seconds().unsigned_abs());
const _: () = assert!(PER_PROJECT_PER_DAY_MAX <= PER_DAY_MAX);
const _: () = assert!(PER_FINDING_MAX >= 1);
const _: () = assert!(
    NEW_FINDINGS_PER_PROJECT_MAX.get() <= database::queries::analyses::DUE_FINDINGS_PER_PROJECT_MAX
);
const _: () =
    assert!(BEARER_PREFIX.len() + crate::mcp_tokens::ENCODED_TOKEN_BODY_BYTES <= TOKEN_BYTES_MAX);
const _: () =
    assert!(PAIRING_PREFIX.len() + crate::mcp_tokens::ENCODED_TOKEN_BODY_BYTES <= TOKEN_BYTES_MAX);

pub type Error = crate::mcp_tokens::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Pairing,
    Bearer,
}

impl TokenKind {
    const fn prefix(self) -> crate::mcp_tokens::TokenPrefix {
        match self {
            Self::Pairing => PAIRING_TOKEN_PREFIX,
            Self::Bearer => BEARER_TOKEN_PREFIX,
        }
    }
}

fn generate_token(
    kind: TokenKind,
) -> Result<(zeroize::Zeroizing<String>, database::types::ci::CiTokenDigest), Error> {
    let prefix = kind.prefix();
    let token = crate::mcp_tokens::generate_random_token(Some(prefix))?;
    assert!(token.starts_with(prefix.as_str()));
    assert_eq!(token.len(), prefix.as_str().len() + crate::mcp_tokens::ENCODED_TOKEN_BODY_BYTES);
    assert!(token.len() <= TOKEN_BYTES_MAX);
    let digest = database::types::ci::CiTokenDigest::from_token_bytes(token.as_bytes());
    Ok((token, digest))
}

#[must_use]
pub enum EnrolOutcome {
    Enrolled {
        analyst: database::queries::analysts::Analyst,
        pairing_token: zeroize::Zeroizing<String>,
    },
    NameTaken,
}

pub async fn enrol(
    pool: &database::Pool,
    name: database::types::analyses::AnalystName,
) -> Result<EnrolOutcome, Error> {
    let (pairing_token, digest) = generate_token(TokenKind::Pairing)?;
    let created = pool
        .write(async move |connection| {
            database::queries::analysts::create(connection, &name, &digest).await
        })
        .await?;
    Ok(match created {
        database::queries::analysts::CreateAnalystOutcome::Created(analyst) => {
            EnrolOutcome::Enrolled { analyst, pairing_token }
        },
        database::queries::analysts::CreateAnalystOutcome::NameTaken => EnrolOutcome::NameTaken,
    })
}

pub async fn list_analysts(
    pool: &database::Pool,
) -> Result<Vec<database::queries::analysts::Analyst>, database::Error> {
    pool.read(async move |connection| database::queries::analysts::list(connection).await).await
}

pub async fn revoke_analyst(
    pool: &database::Pool,
    name: database::types::analyses::AnalystName,
) -> Result<database::queries::analysts::RevokeAnalystOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::analysts::revoke_by_name(connection, &name).await
    })
    .await
}

#[must_use]
pub enum PairOutcome {
    Paired {
        analyst: database::queries::analysts::Analyst,
        bearer_token: zeroize::Zeroizing<String>,
    },
    InvalidToken,
}

pub async fn pair(pool: &database::Pool, pairing_token: &str) -> Result<PairOutcome, Error> {
    if !pairing_token.starts_with(PAIRING_PREFIX) || pairing_token.len() > TOKEN_BYTES_MAX {
        return Ok(PairOutcome::InvalidToken);
    }
    let pairing = database::types::ci::CiTokenDigest::from_token_bytes(pairing_token.as_bytes());
    let (bearer_token, digest) = generate_token(TokenKind::Bearer)?;
    let paired = pool
        .write(async move |connection| {
            database::queries::analysts::pair(connection, &pairing, &digest).await
        })
        .await?;
    Ok(match paired {
        database::queries::analysts::PairAnalystOutcome::Paired(analyst) => {
            PairOutcome::Paired { analyst, bearer_token }
        },
        database::queries::analysts::PairAnalystOutcome::InvalidToken => PairOutcome::InvalidToken,
    })
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthenticateOutcome {
    Authenticated(database::queries::analysts::Analyst),
    InvalidToken,
}

pub async fn authenticate(
    pool: &database::Pool,
    bearer_token: &str,
) -> Result<AuthenticateOutcome, database::Error> {
    if !bearer_token.starts_with(BEARER_PREFIX) || bearer_token.len() > TOKEN_BYTES_MAX {
        return Ok(AuthenticateOutcome::InvalidToken);
    }
    let digest = database::types::ci::CiTokenDigest::from_token_bytes(bearer_token.as_bytes());
    let found = pool
        .read(async move |connection| {
            database::queries::analysts::authenticate(connection, &digest).await
        })
        .await?;
    Ok(found.map_or(AuthenticateOutcome::InvalidToken, AuthenticateOutcome::Authenticated))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spent {
    Day,
    Project,
    Finding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budgets {
    pub used_today: u32,
    pub used_today_by_project: u32,
    pub resets_at: time::OffsetDateTime,
}

impl Budgets {
    #[must_use]
    pub const fn spent(&self) -> Option<Spent> {
        if self.used_today_by_project >= PER_PROJECT_PER_DAY_MAX {
            Some(Spent::Project)
        } else if self.used_today >= PER_DAY_MAX {
            Some(Spent::Day)
        } else {
            None
        }
    }
}

fn day_start(now: time::OffsetDateTime) -> time::OffsetDateTime {
    now.to_offset(time::UtcOffset::UTC).replace_time(time::Time::MIDNIGHT)
}

async fn budgets(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
) -> Result<Budgets, database::Error> {
    let today = day_start(connection.now().get());
    Ok(Budgets {
        used_today: database::queries::analyses::count_requested_since(connection, today).await?,
        used_today_by_project: database::queries::analyses::count_requested_for_project_since(
            connection, project_id, today,
        )
        .await?,
        resets_at: today + time::Duration::DAY,
    })
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestOutcome {
    Queued(Box<database::queries::analyses::Analysis>),
    AlreadyOpen(Box<database::queries::analyses::Analysis>),
    ProjectNotFound,
    ProjectDisabled,
    FindingNotFound,
    NotEnabled,
    NoMapping,
    BudgetSpent(Spent),
}

pub(crate) async fn enqueue_within_budget(
    connection: &mut database::WriteConnection<'_>,
    new: &database::queries::analyses::NewAnalysis,
) -> Result<RequestOutcome, database::Error> {
    let budgets = budgets(connection, new.project_id).await?;
    let spent = match new.ask {
        database::queries::analyses::Ask::Revise { .. } => {
            (budgets.used_today >= PER_DAY_MAX).then_some(Spent::Day)
        },
        _ => budgets.spent(),
    };
    if let Some(spent) = spent {
        return Ok(RequestOutcome::BudgetSpent(spent));
    }
    if let Some(fingerprint) = new.ask.finding() {
        let since = connection.now().get() - time::Duration::days(FINDING_BUDGET_DAYS);
        let used = database::queries::analyses::count_requested_for_finding_since(
            connection,
            fingerprint,
            since,
        )
        .await?;
        if used >= PER_FINDING_MAX {
            return Ok(RequestOutcome::BudgetSpent(Spent::Finding));
        }
    }
    Ok(match database::queries::analyses::enqueue(connection, new).await? {
        database::queries::analyses::EnqueueOutcome::Enqueued(analysis) => {
            RequestOutcome::Queued(analysis)
        },
        database::queries::analyses::EnqueueOutcome::AlreadyOpen(analysis) => {
            RequestOutcome::AlreadyOpen(analysis)
        },
    })
}

pub async fn request(
    pool: &database::Pool,
    lookup: crate::observability::ProjectLookup,
    ask: database::queries::analyses::Ask,
) -> Result<RequestOutcome, database::Error> {
    pool.write(async move |connection| {
        let found = crate::observability::resolve_project(connection, &lookup).await?;
        let Some(project) = found else {
            return Ok(RequestOutcome::ProjectNotFound);
        };
        if !project.enabled {
            return Ok(RequestOutcome::ProjectDisabled);
        }
        if database::queries::analyses::opted_in_at(connection, project.id).await?.is_none() {
            return Ok(RequestOutcome::NotEnabled);
        }
        let mapping =
            database::queries::observability::get_project_observability(connection, project.id)
                .await?;
        if !mapping.is_some_and(|mapping| mapping.enabled) {
            return Ok(RequestOutcome::NoMapping);
        }
        if let Some(fingerprint) = ask.finding() {
            let finding = database::queries::sentinel::get_finding(connection, fingerprint).await?;
            let is_own = finding.is_some_and(|finding| {
                database::queries::analyses::is_evidence_of(&finding.evidence_json, &project.slug)
            });
            if !is_own {
                return Ok(RequestOutcome::FindingNotFound);
            }
        }
        let new = database::queries::analyses::NewAnalysis {
            project_id: project.id,
            ask: ask.clone(),
            trigger: database::types::analyses::AnalysisTrigger::Manual,
        };
        enqueue_within_budget(connection, &new).await
    })
    .await
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Enqueued {
    pub findings: u32,
    pub reviews: u32,
    pub over_budget: u32,
}

pub async fn enqueue_due(pool: &database::Pool) -> Result<Enqueued, database::Error> {
    pool.write(async move |connection| {
        let mut enqueued = Enqueued::default();
        let projects = database::queries::analyses::list_opted_in(connection).await?;
        if projects.is_empty() {
            return Ok(enqueued);
        }
        let now = connection.now().get();
        let today = day_start(now);
        let project_ids: Vec<database::types::ProjectId> =
            projects.iter().map(|project| project.project_id).collect();
        let due = database::queries::analyses::list_findings_never_analyzed_for_projects(
            connection,
            &projects,
            now - FINDING_IS_NEW_FOR,
            NEW_FINDINGS_PER_PROJECT_MAX,
        )
        .await?;
        let had_daily =
            database::queries::analyses::projects_with_daily_since(connection, &project_ids, today)
                .await?;
        let projects_needing_daily: Vec<database::types::ProjectId> = projects
            .iter()
            .map(|project| project.project_id)
            .filter(|id| !had_daily.contains(id))
            .collect();
        if due.is_empty() && projects_needing_daily.is_empty() {
            return Ok(enqueued);
        }

        let mut used_today =
            database::queries::analyses::count_requested_since(connection, today).await?;
        let mut used_by_project = database::queries::analyses::count_requested_for_projects_since(
            connection,
            &project_ids,
            today,
        )
        .await?;
        let open_reviews = if projects_needing_daily.is_empty() {
            std::collections::BTreeSet::new()
        } else {
            database::queries::analyses::open_reviews_for_projects(
                connection,
                &projects_needing_daily,
            )
            .await?
        };

        let used_by_projects_total: u64 =
            used_by_project.values().map(|count| u64::from(*count)).sum();
        assert!(
            used_by_projects_total <= u64::from(used_today),
            "non-revise per-project counts cannot exceed global count"
        );

        let candidates_total = due.len() + projects_needing_daily.len();
        let mut to_insert = Vec::with_capacity(
            usize::try_from(PER_DAY_MAX.saturating_sub(used_today))
                .unwrap_or_else(|_| unreachable!("PER_DAY_MAX fits in usize")),
        );
        for (project_id, finding) in due {
            let budgets = Budgets {
                used_today,
                used_today_by_project: used_by_project.get(&project_id).copied().unwrap_or(0),
                resets_at: today + time::Duration::DAY,
            };
            if budgets.spent().is_some() {
                enqueued.over_budget += 1;
                continue;
            }
            to_insert.push(database::queries::analyses::NewAnalysis {
                project_id,
                ask: database::queries::analyses::Ask::Explain(finding.fingerprint),
                trigger: database::types::analyses::AnalysisTrigger::Finding,
            });
            used_today += 1;
            *used_by_project.entry(project_id).or_insert(0) += 1;
            enqueued.findings += 1;
        }
        for project_id in projects_needing_daily {
            let budgets = Budgets {
                used_today,
                used_today_by_project: used_by_project.get(&project_id).copied().unwrap_or(0),
                resets_at: today + time::Duration::DAY,
            };
            if budgets.spent().is_some() {
                enqueued.over_budget += 1;
                continue;
            }
            if open_reviews.contains(&project_id) {
                continue;
            }
            to_insert.push(database::queries::analyses::NewAnalysis {
                project_id,
                ask: database::queries::analyses::Ask::Review,
                trigger: database::types::analyses::AnalysisTrigger::Daily,
            });
            used_today += 1;
            *used_by_project.entry(project_id).or_insert(0) += 1;
            enqueued.reviews += 1;
        }

        let inserted_count = enqueued.findings + enqueued.reviews;
        assert_eq!(
            to_insert.len(),
            usize::try_from(inserted_count)
                .unwrap_or_else(|_| unreachable!("bounded by PER_DAY_MAX"))
        );
        assert!(inserted_count <= PER_DAY_MAX);
        assert!(
            usize::try_from(inserted_count + enqueued.over_budget)
                .unwrap_or_else(|_| unreachable!("bounded by candidates_total"))
                <= candidates_total
        );
        database::queries::analyses::insert_queued_batch(connection, &to_insert).await?;
        Ok(enqueued)
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetEnabledOutcome {
    Enabled,
    Disabled { cancelled: usize },
    ProjectNotFound,
    NoMapping,
}

pub async fn set_enabled(
    pool: &database::Pool,
    lookup: crate::observability::ProjectLookup,
    enabled: bool,
) -> Result<SetEnabledOutcome, database::Error> {
    pool.write(async move |connection| {
        let found = crate::observability::resolve_project(connection, &lookup).await?;
        let Some(project) = found else {
            return Ok(SetEnabledOutcome::ProjectNotFound);
        };
        if !enabled {
            let cancelled = database::queries::analyses::opt_out(connection, project.id).await?;
            return Ok(SetEnabledOutcome::Disabled { cancelled });
        }
        let mapping =
            database::queries::observability::get_project_observability(connection, project.id)
                .await?;
        if mapping.is_none() {
            return Ok(SetEnabledOutcome::NoMapping);
        }
        database::queries::analyses::opt_in(connection, project.id).await?;
        Ok(SetEnabledOutcome::Enabled)
    })
    .await
}

#[derive(Debug, Clone, PartialEq)]
pub struct Overview {
    pub enabled_at: Option<time::OffsetDateTime>,
    pub budgets: Budgets,
    pub analyses: Vec<database::queries::analyses::Analysis>,
    pub results: database::queries::analyses::Results,
    pub proposals: Vec<database::queries::reviews::ChartedProposal>,
    pub insights: Vec<review::Ranked>,
    pub links: Vec<database::queries::reviews::FeedLink>,
    pub runner_last_seen_at: Option<time::OffsetDateTime>,
    pub at: time::OffsetDateTime,
}

impl Overview {
    #[must_use]
    pub fn runner_is_online(&self) -> bool {
        self.runner_last_seen_at.is_some_and(|seen| self.at - seen <= RUNNER_IS_ONLINE_FOR)
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum OverviewOutcome {
    Found(Box<Overview>),
    ProjectNotFound,
}

pub async fn overview(
    pool: &database::Pool,
    lookup: crate::observability::ProjectLookup,
    limit: std::num::NonZeroU16,
) -> Result<OverviewOutcome, database::Error> {
    pool.read(async move |connection| {
        let found = crate::observability::resolve_project(connection, &lookup).await?;
        let Some(project) = found else {
            return Ok(OverviewOutcome::ProjectNotFound);
        };
        let analyses =
            database::queries::analyses::list_for_project(connection, project.id, limit).await?;
        let ids: Vec<database::types::AnalysisId> =
            analyses.iter().map(|analysis| analysis.id).collect();
        let proposals = database::queries::reviews::open_proposals(connection, project.id).await?;
        let insights =
            database::queries::reviews::insights_of_project(connection, project.id).await?;
        let unwanted =
            database::queries::reviews::unwanted_citations(connection, project.id).await?;
        let mut feeds = review::feeds_of(insights.iter());
        feeds.extend(proposals.iter().map(|charted| charted.proposal.feed_id));
        feeds.sort_unstable();
        feeds.dedup();
        Ok(OverviewOutcome::Found(Box::new(Overview {
            enabled_at: database::queries::analyses::opted_in_at(connection, project.id).await?,
            budgets: budgets(connection, project.id).await?,
            results: database::queries::analyses::results_of(connection, &ids).await?,
            analyses,
            links: database::queries::reviews::feed_links(connection, &feeds).await?,
            proposals,
            insights: review::ranked(insights, &unwanted),
            runner_last_seen_at: database::queries::analysts::last_seen_at(connection).await?,
            at: connection.now().get(),
        })))
    })
    .await
}

pub struct Assignment {
    pub analysis: database::queries::analyses::Analysis,
    pub project_slug: database::types::ProjectSlug,
    pub prompt: String,
    pub schema: serde_json::Value,
    pub mcp_token: zeroize::Zeroizing<String>,
    pub subject: Option<crate::designs::Subject>,
}

impl std::fmt::Debug for Assignment {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Assignment")
            .field("analysis", &self.analysis)
            .field("project_slug", &self.project_slug)
            .finish_non_exhaustive()
    }
}

fn token_ttl() -> database::types::mcp::AnalystTokenTtl {
    (RUN_MAX + TOKEN_OUTLIVES_RUN_BY)
        .try_into()
        .ok()
        .and_then(|ttl| database::types::mcp::McpTokenTtl::try_new(ttl).ok())
        .and_then(|ttl| database::types::mcp::AnalystTokenTtl::try_from(ttl).ok())
        .unwrap_or_else(|| unreachable!("an analysis runs for minutes, not a day"))
}

#[must_use]
#[derive(Debug)]
pub enum LeaseOutcome {
    Leased(Box<Assignment>),
    QueueEmpty,
}

pub async fn lease(
    pool: &database::Pool,
    analyst_id: database::types::AnalystId,
    renders: database::queries::analyses::Renders,
    context_file_reader: Option<&dyn context_files::ContextFileReader>,
) -> Result<LeaseOutcome, Error> {
    let (token, digest) = crate::mcp_tokens::generate_token()?;
    let leased = pool
        .write(async move |connection| {
            if !database::queries::analysts::seen(connection, analyst_id).await? {
                return Ok(None);
            }
            if let Some(left) = database::queries::analyses::held_by(connection, analyst_id).await?
            {
                let expired = database::types::analyses::AnalysisFailure::LeaseExpired;
                let why = database::queries::analyses::Return::Failed(expired);
                database::queries::analyses::give_back(connection, &left, why).await?;
            }
            let Some(queued) =
                database::queries::analyses::next_queued(connection, renders).await?
            else {
                return Ok(None);
            };
            let now = connection.now().get();
            let analysis = database::queries::analyses::lease(
                connection,
                &queued,
                analyst_id,
                now + LEASE,
                now + RUN_MAX,
            )
            .await?;
            if *analysis.attempts > 1 {
                database::queries::analyses::replace_context_files(connection, analysis.id, &[])
                    .await?;
            }
            let ttl = token_ttl();
            database::queries::mcp_tokens::create_for_analysis(connection, &analysis, ttl, &digest)
                .await?;
            let background = ask::background(connection, &analysis).await?;
            Ok(Some((analysis, background)))
        })
        .await?;
    let Some((analysis, mut background)) = leased else {
        return Ok(LeaseOutcome::QueueEmpty);
    };
    if let Some(looking) = background.task.looking_mut() {
        let loaded = context_files::load_for_run(
            context_file_reader,
            &looking.project_repo,
            &looking.context,
        )
        .await;
        if !loaded.recorded.is_empty() {
            let analysis_id = analysis.id;
            let recorded = loaded.recorded;
            pool.write(async move |connection| {
                database::queries::analyses::replace_context_files(
                    connection,
                    analysis_id,
                    &recorded,
                )
                .await
            })
            .await?;
        }
        looking.repo_files = loaded.bodies;
    }
    Ok(LeaseOutcome::Leased(Box::new(Assignment {
        prompt: ask::prompt(&background),
        schema: answer::schema(&analysis.ask()),
        subject: background.task.subject(),
        project_slug: background.project_slug,
        mcp_token: token,
        analysis,
    })))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claim {
    pub analyst_id: database::types::AnalystId,
    pub analysis: database::types::Uuidv7,
    pub attempt: database::types::NonNegativeSmallint,
}

async fn claimed(
    connection: &mut database::WriteConnection<'_>,
    claim: Claim,
) -> Result<Option<database::queries::analyses::Analysis>, database::Error> {
    let Claim { analyst_id, analysis, attempt } = claim;
    database::queries::analyses::leased(connection, analyst_id, analysis, attempt).await
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewOutcome {
    Renewed,
    NotHeld,
}

pub async fn renew(pool: &database::Pool, claim: Claim) -> Result<RenewOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::analysts::seen(connection, claim.analyst_id).await?;
        let Some(held) = claimed(connection, claim).await? else {
            return Ok(RenewOutcome::NotHeld);
        };
        let deadline = held
            .deadline_at
            .unwrap_or_else(|| unreachable!("analyses_state_machine gives a lease a deadline"));
        let now = connection.now().get();
        if now >= deadline {
            let timeout = database::types::analyses::AnalysisFailure::Timeout;
            let why = database::queries::analyses::Return::Failed(timeout);
            database::queries::analyses::give_back(connection, &held, why).await?;
            return Ok(RenewOutcome::NotHeld);
        }
        let until = (now + LEASE).min(deadline);
        database::queries::analyses::renew(connection, &held, until).await?;
        Ok(RenewOutcome::Renewed)
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndOutcome {
    Ended(database::types::analyses::AnalysisState),
    NotHeld,
}

pub async fn give_back(
    pool: &database::Pool,
    claim: Claim,
    why: database::queries::analyses::Return,
    usage: Option<database::queries::analyses::Usage>,
) -> Result<EndOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(held) = claimed(connection, claim).await? else {
            return Ok(EndOutcome::NotHeld);
        };
        if let Some(usage) = &usage {
            database::queries::analyses::record_usage(connection, &held, usage).await?;
        }
        let state = database::queries::analyses::give_back(connection, &held, why).await?;
        Ok(EndOutcome::Ended(state))
    })
    .await
}

pub async fn expire(pool: &database::Pool) -> Result<usize, database::Error> {
    pool.write(async move |connection| {
        database::queries::analyses::expire(connection, EXPIRED_AT_ONCE_MAX).await
    })
    .await
}

enum Begun {
    Ended(EndOutcome),
    Verifying {
        analysis: Box<database::queries::analyses::Analysis>,
        token_id: database::types::McpTokenId,
        answer: Box<answer::Answer>,
    },
}

async fn begin(
    pool: &database::Pool,
    claim: Claim,
    usage: database::queries::analyses::Usage,
    result_json: String,
    rendering: crate::designs::Rendering,
) -> Result<Begun, database::Error> {
    pool.write(async move |connection| {
        let Some(held) = claimed(connection, claim).await? else {
            return Ok(Begun::Ended(EndOutcome::NotHeld));
        };
        database::queries::analyses::record_usage(connection, &held, &usage).await?;
        let answer = match answer::parse(&held.ask(), &result_json, rendering.clone()) {
            Ok(answer) => answer,
            Err(error) => {
                tracing::info!(analysis = %*held.public_id, %error, "an analysis isn't valid");
                let invalid = database::types::analyses::AnalysisFailure::InvalidResult;
                let why = database::queries::analyses::Return::Failed(invalid);
                let state = database::queries::analyses::give_back(connection, &held, why).await?;
                return Ok(Begun::Ended(EndOutcome::Ended(state)));
            },
        };
        let revoked =
            database::queries::mcp_tokens::revoke_for_analysis(connection, held.id).await?;
        let token_id =
            revoked.unwrap_or_else(|| unreachable!("a leased analysis has a token until it ends"));
        let until = connection.now().get() + VERIFY_LEASE;
        database::queries::analyses::begin_verifying(connection, &held, until).await?;
        Ok(Begun::Verifying { analysis: Box::new(held), token_id, answer: Box::new(answer) })
    })
    .await
}

pub async fn complete(
    sources: verify::Sources<'_>,
    claim: Claim,
    usage: database::queries::analyses::Usage,
    result_json: String,
    rendering: crate::designs::Rendering,
) -> Result<EndOutcome, database::Error> {
    let pool = sources.garimpo.pool;
    let begun = begin(pool, claim, usage, result_json, rendering).await?;
    let (analysis, token_id, answer) = match begun {
        Begun::Ended(outcome) => return Ok(outcome),
        Begun::Verifying { analysis, token_id, answer } => (analysis, token_id, answer),
    };
    let verifying = verify::verify(sources, &analysis, token_id, &answer);
    let verified = match tokio::time::timeout(VERIFY_MAX, verifying).await {
        Ok(verified) => verified?,
        Err(_) => Err(verify::Unavailable),
    };
    pool.write(async move |connection| {
        let found =
            database::queries::analyses::verifying(connection, analysis.id, claim.attempt).await?;
        let Some(held) = found else {
            return Ok(EndOutcome::NotHeld);
        };
        let state = if let Ok(verified) = &verified {
            verify::store(connection, &held, verified).await?;
            database::types::analyses::AnalysisState::Completed
        } else {
            let failure = database::types::analyses::AnalysisFailure::VerificationUnavailable;
            let why = database::queries::analyses::Return::Failed(failure);
            database::queries::analyses::give_back(connection, &held, why).await?
        };
        Ok(EndOutcome::Ended(state))
    })
    .await
}
