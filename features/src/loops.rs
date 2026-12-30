pub mod brief;
pub mod home;
pub mod setup;
pub mod templates;

pub const BUDGET_WINDOW: time::Duration = time::Duration::days(7);
pub const TRACK_TRANSACTIONS_MAX: u16 = TRACK_PAGES_MAX * 2 + 2;

const TRACK_PAGES_MAX: u16 = 4;
pub(crate) const TRACKED_TOGETHER_MAX: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRef {
    pub public_id: database::types::Uuidv7,
    pub slug: database::types::ProjectSlug,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopSummary {
    pub found: database::queries::loops::Loop,
    pub used: database::queries::loops::Used,
    pub last_run: Option<database::queries::analyses::Analysis>,
    pub new_suggestions: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectLoops {
    pub project: ProjectRef,
    pub context: Vec<database::queries::loops::ContextItem>,
    pub loops: Vec<LoopSummary>,
    pub context_files: Vec<database::queries::analyses::ContextFile>,
}

const _: () = assert!(
    database::queries::loops::LOOPS_PER_PROJECT_MAX <= database::queries::analyses::LISTED_MAX
);
const _: () = assert!(RUNS_LISTED.get() <= database::queries::analyses::LISTED_MAX);

const ONE: std::num::NonZeroU16 = std::num::NonZeroU16::new(1).unwrap();
const RUNS_LISTED: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(database::queries::loops::RUNS_LISTED_MAX).unwrap();
const SUGGESTIONS_LISTED: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(database::queries::suggestions::LISTED_MAX).unwrap();

async fn used(
    connection: &mut database::ReadConnection<'_>,
    loop_id: database::types::LoopId,
) -> Result<database::queries::loops::Used, database::Error> {
    let since = connection.now().get() - BUDGET_WINDOW;
    database::queries::loops::used_since(connection, loop_id, since).await
}

async fn summary(
    connection: &mut database::ReadConnection<'_>,
    found: database::queries::loops::Loop,
) -> Result<LoopSummary, database::Error> {
    let runs = database::queries::loops::list_runs(connection, found.id, ONE).await?;
    Ok(LoopSummary {
        used: used(connection, found.id).await?,
        last_run: runs.into_iter().next(),
        new_suggestions: database::queries::suggestions::count_new(connection, found.id).await?,
        found,
    })
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectLoopsOutcome {
    Found(Box<ProjectLoops>),
    ProjectNotFound,
}

pub async fn of_project(
    pool: &database::Pool,
    lookup: crate::observability::ProjectLookup,
) -> Result<ProjectLoopsOutcome, database::Error> {
    pool.read(async move |connection| {
        let found = crate::observability::resolve_project(connection, &lookup).await?;
        let Some(project) = found else {
            return Ok(ProjectLoopsOutcome::ProjectNotFound);
        };
        let found_loops =
            database::queries::loops::list_for_project(connection, project.id).await?;
        let loops = if found_loops.is_empty() {
            Vec::new()
        } else {
            let loop_ids: Vec<_> = found_loops.iter().map(|found| found.id).collect();
            let since = connection.now().get() - BUDGET_WINDOW;
            let mut last_runs =
                database::queries::loops::last_runs_for_loops(connection, &loop_ids).await?;
            let used = database::queries::loops::used_since_for_loops(connection, &loop_ids, since)
                .await?;
            let new_suggestions =
                database::queries::suggestions::count_new_for_loops(connection, &loop_ids).await?;
            let loops: Vec<LoopSummary> = found_loops
                .into_iter()
                .map(|found| {
                    let id = found.id;
                    LoopSummary {
                        used: used.get(&id).copied().unwrap_or_default(),
                        last_run: last_runs.remove(&id),
                        new_suggestions: new_suggestions.get(&id).copied().unwrap_or(0),
                        found,
                    }
                })
                .collect();
            assert!(last_runs.is_empty());
            loops
        };
        let context = database::queries::loops::list_context(connection, project.id).await?;
        let has_repo_files = context
            .iter()
            .any(|item| item.content.kind() == database::types::loops::ContextKind::RepoFile);
        let context_files = if has_repo_files {
            let last_run_ids: Vec<database::types::AnalysisId> = loops
                .iter()
                .filter_map(|found| found.last_run.as_ref().map(|run| run.id))
                .collect();
            database::queries::analyses::context_files_of(connection, &last_run_ids).await?
        } else {
            Vec::new()
        };
        Ok(ProjectLoopsOutcome::Found(Box::new(ProjectLoops {
            project: ProjectRef { public_id: project.public_id, slug: project.slug },
            context,
            loops,
            context_files,
        })))
    })
    .await
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoopDetail {
    pub project: ProjectRef,
    pub summary: LoopSummary,
    pub runs: Vec<database::queries::analyses::Analysis>,
    pub rejections: Vec<database::queries::analyses::Rejection>,
    pub context_files: Vec<database::queries::analyses::ContextFile>,
    pub suggestions: Vec<database::queries::suggestions::Suggestion>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum LoopOutcome {
    Found(Box<LoopDetail>),
    NotFound,
}

pub async fn get(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<LoopOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(found) = database::queries::loops::get(connection, public_id).await? else {
            return Ok(LoopOutcome::NotFound);
        };
        let project =
            database::queries::mcp_read::get_project_ref_by_id(connection, found.project_id)
                .await?;
        let runs = database::queries::loops::list_runs(connection, found.id, RUNS_LISTED).await?;
        let ids: Vec<database::types::AnalysisId> = runs.iter().map(|run| run.id).collect();
        let suggestions =
            database::queries::suggestions::list_of_loop(connection, found.id, SUGGESTIONS_LISTED)
                .await?;
        Ok(LoopOutcome::Found(Box::new(LoopDetail {
            project: ProjectRef { public_id: project.public_id, slug: project.slug },
            rejections: database::queries::analyses::results_of(connection, &ids).await?.rejections,
            context_files: database::queries::analyses::context_files_of(connection, &ids).await?,
            summary: summary(connection, found).await?,
            runs,
            suggestions,
        })))
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved(Box<database::queries::loops::Loop>),
    NotFound,
    NameTaken,
    TooMany,
    Misfit(templates::Misfit),
}

fn saved(outcome: database::queries::loops::SaveLoopOutcome) -> SaveOutcome {
    match outcome {
        database::queries::loops::SaveLoopOutcome::Saved(found) => SaveOutcome::Saved(found),
        database::queries::loops::SaveLoopOutcome::NameTaken => SaveOutcome::NameTaken,
        database::queries::loops::SaveLoopOutcome::TooMany => SaveOutcome::TooMany,
    }
}

pub async fn create(
    pool: &database::Pool,
    lookup: crate::observability::ProjectLookup,
    settings: database::queries::loops::LoopSettings,
) -> Result<SaveOutcome, database::Error> {
    let template = settings.template.as_ref().and_then(|slug| templates::find(slug.as_str()));
    if let Some(Err(misfit)) = template.map(|template| template.check(&settings)) {
        return Ok(SaveOutcome::Misfit(misfit));
    }
    pool.write(async move |connection| {
        let found = crate::observability::resolve_project(connection, &lookup).await?;
        let Some(project) = found else {
            return Ok(SaveOutcome::NotFound);
        };
        Ok(saved(database::queries::loops::create(connection, project.id, &settings).await?))
    })
    .await
}

pub async fn update(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    settings: database::queries::loops::LoopSettings,
) -> Result<SaveOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(found) = database::queries::loops::get(connection, public_id).await? else {
            return Ok(SaveOutcome::NotFound);
        };
        let template = templates::of(&found);
        if let Some(Err(misfit)) = template.map(|template| template.check(&settings)) {
            return Ok(SaveOutcome::Misfit(misfit));
        }
        Ok(saved(database::queries::loops::update(connection, &found, &settings).await?))
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseOutcome {
    Set { cancelled: usize },
    NotFound,
}

pub async fn set_paused(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    paused: bool,
) -> Result<PauseOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(found) = database::queries::loops::get(connection, public_id).await? else {
            return Ok(PauseOutcome::NotFound);
        };
        database::queries::loops::set_paused(connection, &found, paused).await?;
        let cancelled = if paused {
            database::queries::analyses::cancel_for_loop(connection, found.id).await?
        } else {
            0
        };
        Ok(PauseOutcome::Set { cancelled })
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddContextOutcome {
    Added(database::queries::loops::ContextItem),
    ProjectNotFound,
    TooMany,
}

pub async fn add_context(
    pool: &database::Pool,
    lookup: crate::observability::ProjectLookup,
    title: database::types::loops::LoopName,
    new: database::queries::loops::NewContext,
) -> Result<AddContextOutcome, database::Error> {
    pool.write(async move |connection| {
        let found = crate::observability::resolve_project(connection, &lookup).await?;
        let Some(project) = found else {
            return Ok(AddContextOutcome::ProjectNotFound);
        };
        let added =
            database::queries::loops::add_context(connection, project.id, &title, &new).await?;
        Ok(match added {
            database::queries::loops::AddContextOutcome::Added(item) => {
                AddContextOutcome::Added(item)
            },
            database::queries::loops::AddContextOutcome::TooMany => AddContextOutcome::TooMany,
        })
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateContextOutcome {
    Updated(database::queries::loops::ContextItem),
    NotFound,
    ReadOnly,
}

pub async fn update_context(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    title: database::types::loops::LoopName,
    new: database::queries::loops::NewContext,
) -> Result<UpdateContextOutcome, database::Error> {
    pool.write(async move |connection| {
        let updated =
            database::queries::loops::update_context(connection, public_id, &title, &new).await?;
        Ok(match updated {
            database::queries::loops::UpdateContextOutcome::Updated(item) => {
                UpdateContextOutcome::Updated(item)
            },
            database::queries::loops::UpdateContextOutcome::NotFound => {
                UpdateContextOutcome::NotFound
            },
            database::queries::loops::UpdateContextOutcome::ReadOnly => {
                UpdateContextOutcome::ReadOnly
            },
        })
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveContextOutcome {
    Removed,
    NotFound,
}

pub async fn remove_context(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<RemoveContextOutcome, database::Error> {
    let removed = pool
        .write(async move |connection| {
            database::queries::loops::remove_context(connection, public_id).await
        })
        .await?;
    Ok(if removed { RemoveContextOutcome::Removed } else { RemoveContextOutcome::NotFound })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spent {
    Runs,
    Tokens,
    Analyses(crate::analyses::Spent),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    Queued(Box<database::queries::analyses::Analysis>),
    AlreadyOpen(Box<database::queries::analyses::Analysis>),
    NotFound,
    Paused,
    ProjectDisabled,
    BudgetSpent(Spent),
}

#[must_use]
pub fn spent(
    found: &database::queries::loops::Loop,
    used: &database::queries::loops::Used,
) -> Option<Spent> {
    let runs_max = u32::try_from(*found.runs_per_week_max)
        .unwrap_or_else(|_| unreachable!("a budget is positive"));
    let tokens_max = u64::try_from(*found.tokens_per_week_max)
        .unwrap_or_else(|_| unreachable!("a budget is positive"));
    if used.runs >= runs_max {
        Some(Spent::Runs)
    } else if used.tokens >= tokens_max {
        Some(Spent::Tokens)
    } else {
        None
    }
}

fn look(found: &database::queries::loops::Loop) -> database::queries::analyses::Ask {
    let loop_id = found.id;
    match found.page_url.clone() {
        Some(page) => database::queries::analyses::Ask::Design { loop_id, page },
        None => database::queries::analyses::Ask::Suggest { loop_id, tour: found.tour.clone() },
    }
}

enum EnqueueOutcome {
    Queued(Box<database::queries::analyses::Analysis>),
    AlreadyOpen(Box<database::queries::analyses::Analysis>),
    BudgetSpent(Spent),
}

impl From<EnqueueOutcome> for RunOutcome {
    fn from(outcome: EnqueueOutcome) -> Self {
        match outcome {
            EnqueueOutcome::Queued(analysis) => Self::Queued(analysis),
            EnqueueOutcome::AlreadyOpen(analysis) => Self::AlreadyOpen(analysis),
            EnqueueOutcome::BudgetSpent(spent) => Self::BudgetSpent(spent),
        }
    }
}

async fn enqueue_with_used(
    connection: &mut database::WriteConnection<'_>,
    found: &database::queries::loops::Loop,
    used: &database::queries::loops::Used,
    ask: database::queries::analyses::Ask,
    trigger: database::types::analyses::AnalysisTrigger,
) -> Result<EnqueueOutcome, database::Error> {
    assert_eq!(ask.loop_id(), Some(found.id));
    if let Some(spent) = spent(found, used) {
        return Ok(EnqueueOutcome::BudgetSpent(spent));
    }
    let new =
        database::queries::analyses::NewAnalysis { project_id: found.project_id, ask, trigger };
    Ok(match crate::analyses::enqueue_within_budget(connection, &new).await? {
        crate::analyses::RequestOutcome::Queued(analysis) => EnqueueOutcome::Queued(analysis),
        crate::analyses::RequestOutcome::AlreadyOpen(analysis) => {
            EnqueueOutcome::AlreadyOpen(analysis)
        },
        crate::analyses::RequestOutcome::BudgetSpent(spent) => {
            EnqueueOutcome::BudgetSpent(Spent::Analyses(spent))
        },
        crate::analyses::RequestOutcome::ProjectNotFound
        | crate::analyses::RequestOutcome::ProjectDisabled
        | crate::analyses::RequestOutcome::FindingNotFound
        | crate::analyses::RequestOutcome::NotEnabled
        | crate::analyses::RequestOutcome::NoMapping => {
            unreachable!("enqueue_within_budget answers only for the budget and the queue")
        },
    })
}

async fn enqueue(
    connection: &mut database::WriteConnection<'_>,
    found: &database::queries::loops::Loop,
    ask: database::queries::analyses::Ask,
    trigger: database::types::analyses::AnalysisTrigger,
) -> Result<EnqueueOutcome, database::Error> {
    let used = used(connection, found.id).await?;
    enqueue_with_used(connection, found, &used, ask, trigger).await
}

pub async fn run(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<RunOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(found) = database::queries::loops::get(connection, public_id).await? else {
            return Ok(RunOutcome::NotFound);
        };
        if found.paused_at.is_some() {
            return Ok(RunOutcome::Paused);
        }
        let project = database::queries::projects::get_by_id(connection, found.project_id).await?;
        if !project.is_some_and(|project| project.enabled) {
            return Ok(RunOutcome::ProjectDisabled);
        }
        let last = database::queries::loops::list_runs(connection, found.id, ONE).await?;
        if let Some(open) = last.into_iter().find(|run| run.finished_at.is_none()) {
            return Ok(RunOutcome::AlreadyOpen(Box::new(open)));
        }
        let manual = database::types::analyses::AnalysisTrigger::Manual;
        Ok(enqueue(connection, &found, look(&found), manual).await?.into())
    })
    .await
}

#[must_use]
pub fn is_due(
    cadence: database::types::loops::LoopCadence,
    last_requested_at: Option<time::OffsetDateTime>,
    now: time::OffsetDateTime,
) -> bool {
    let every = match cadence {
        database::types::loops::LoopCadence::Manual => return false,
        database::types::loops::LoopCadence::Daily => time::Duration::DAY,
        database::types::loops::LoopCadence::Weekly => time::Duration::WEEK,
    };
    last_requested_at.is_none_or(|last| last + every <= now)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Enqueued {
    pub runs: u32,
    pub over_budget: u32,
}

pub async fn enqueue_due(pool: &database::Pool) -> Result<Enqueued, database::Error> {
    pool.write(async move |connection| {
        let mut enqueued = Enqueued::default();
        let now = connection.now().get();
        let loops = database::queries::loops::list_on_a_cadence(connection).await?;
        if loops.is_empty() {
            return Ok(enqueued);
        }
        let loop_ids: Vec<_> = loops.iter().map(|found| found.id).collect();
        let last_requested_at =
            database::queries::loops::last_run_requested_at_for_loops(connection, &loop_ids)
                .await?;
        let due: Vec<_> = loops
            .into_iter()
            .filter(|found| is_due(found.cadence, last_requested_at.get(&found.id).copied(), now))
            .collect();
        if due.is_empty() {
            return Ok(enqueued);
        }
        let due_ids: Vec<_> = due.iter().map(|found| found.id).collect();
        let used_by_loop = database::queries::loops::used_since_for_loops(
            connection,
            &due_ids,
            now - BUDGET_WINDOW,
        )
        .await?;
        for found in due {
            let used = used_by_loop.get(&found.id).copied().unwrap_or_default();
            let cadence = database::types::analyses::AnalysisTrigger::Cadence;
            match enqueue_with_used(connection, &found, &used, look(&found), cadence).await? {
                EnqueueOutcome::Queued(_) => enqueued.runs += 1,
                EnqueueOutcome::BudgetSpent(_) => enqueued.over_budget += 1,
                EnqueueOutcome::AlreadyOpen(_) => {},
            }
        }
        Ok(enqueued)
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum SuggestionOutcome {
    Found { detail: Box<database::queries::suggestions::Detail>, at: time::OffsetDateTime },
    NotFound,
}

pub async fn suggestion(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<SuggestionOutcome, database::Error> {
    pool.read(async move |connection| {
        let at = connection.now().get();
        let found = database::queries::suggestions::get(connection, public_id).await?;
        Ok(found.map_or(SuggestionOutcome::NotFound, |detail| SuggestionOutcome::Found {
            detail: Box::new(detail),
            at,
        }))
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartOutcome {
    Started { issue_number: database::types::PositiveInteger, issue_url: String },
    FiledButNotRecorded { issue_url: String },
    NotFound,
    NoSuchOption,
    NeedsVersion,
    NoSuchVersion,
    NotAccessible,
    NotNew(database::types::loops::SuggestionState),
    BeingStarted,
    GithubNotConfigured,
    GithubRefused(String),
    GithubUnconfirmed(String),
}

pub async fn start(
    pool: &database::Pool,
    opener: Option<&dyn crate::insights::IssueOpener>,
    public_id: database::types::Uuidv7,
    option: usize,
    version: Option<database::types::Uuidv7>,
    draft: &brief::Draft,
    by: crate::inbox::deeds::By,
) -> Result<StartOutcome, database::Error> {
    let Some(opener) = opener else {
        return Ok(StartOutcome::GithubNotConfigured);
    };
    let reserved = pool
        .write(async move |connection| {
            database::queries::suggestions::reserve(connection, public_id, option, version).await
        })
        .await?;
    let (detail, until) = match reserved {
        database::queries::suggestions::ReserveOutcome::Reserved { detail, until } => {
            (detail, until)
        },
        database::queries::suggestions::ReserveOutcome::NotFound => {
            return Ok(StartOutcome::NotFound);
        },
        database::queries::suggestions::ReserveOutcome::NoSuchOption => {
            return Ok(StartOutcome::NoSuchOption);
        },
        database::queries::suggestions::ReserveOutcome::NeedsVersion => {
            return Ok(StartOutcome::NeedsVersion);
        },
        database::queries::suggestions::ReserveOutcome::NoSuchVersion => {
            return Ok(StartOutcome::NoSuchVersion);
        },
        database::queries::suggestions::ReserveOutcome::NotAccessible => {
            return Ok(StartOutcome::NotAccessible);
        },
        database::queries::suggestions::ReserveOutcome::NotNew(state) => {
            return Ok(StartOutcome::NotNew(state));
        },
        database::queries::suggestions::ReserveOutcome::BeingStarted { .. } => {
            return Ok(StartOutcome::BeingStarted);
        },
    };
    let listed = &detail.listed;
    let id = listed.suggestion.id;
    let version_id = version
        .and_then(|version| detail.design.as_ref()?.version(version).map(|version| version.id));
    let base = opener.details_base_url().map(|base| base.trim_end_matches('/').to_owned());
    let body = format!("{}\n\n{}\n", draft.body, brief::footer(public_id, base.as_deref()));
    let answer = opener
        .open_issue(
            &listed.github_owner,
            &listed.github_repo,
            listed.installation_id,
            &draft.title,
            &body,
            &[brief::LABEL.to_owned()],
        )
        .await;
    let issue = match answer {
        Ok(issue) => issue,
        Err(error) => {
            let (why, outcome) = match error {
                crate::insights::IssueOpenError::Refused(message) => (
                    database::queries::suggestions::Unfiled::Refused,
                    StartOutcome::GithubRefused(message),
                ),
                crate::insights::IssueOpenError::Unconfirmed(message) => (
                    database::queries::suggestions::Unfiled::Unconfirmed,
                    StartOutcome::GithubUnconfirmed(message),
                ),
            };
            let released = pool
                .write(async move |connection| {
                    database::queries::suggestions::release(connection, id, until, why).await
                })
                .await?;
            if !released {
                tracing::warn!(suggestion = %*public_id, "a start outlived its reservation");
            }
            return Ok(outcome);
        },
    };
    let filed = match issue.url.as_str().try_into() {
        Ok(issue_url) => {
            let filed = database::queries::suggestions::Filed {
                option,
                version_id,
                issue_number: issue.number,
                issue_url,
            };
            let chosen = detail
                .options
                .get(option)
                .and_then(|option| crate::sentinel::non_empty(option.title.as_str()));
            pool.write(async move |connection| {
                let started =
                    database::queries::suggestions::start(connection, id, until, &filed).await?;
                if started {
                    let item = database::queries::inbox::Item::Suggestion(id);
                    let deed = database::queries::inbox::Deed::Start;
                    crate::inbox::deeds::record(connection, &item, &deed, chosen.as_ref(), by)
                        .await?;
                }
                Ok(started)
            })
            .await
        },
        Err(error) => {
            tracing::error!(%error, "GitHub gave an issue an address that garimpo can't store");
            Ok(false)
        },
    };
    match filed {
        Ok(true) => Ok(StartOutcome::Started { issue_number: issue.number, issue_url: issue.url }),
        Ok(false) => Ok(StartOutcome::FiledButNotRecorded { issue_url: issue.url }),
        Err(error) => {
            tracing::error!(
                %error, suggestion = %*public_id, issue = issue.url, "filed an issue unrecorded"
            );
            Ok(StartOutcome::FiledButNotRecorded { issue_url: issue.url })
        },
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenOutcome {
    Found(database::types::design::WebpImage),
    NotFound,
}

pub async fn screen(
    pool: &database::Pool,
    suggestion: database::types::Uuidv7,
    screen: database::types::Uuidv7,
) -> Result<ScreenOutcome, database::Error> {
    pool.read(async move |connection| {
        let found = database::queries::designs::image(connection, suggestion, screen).await?;
        Ok(found.map_or(ScreenOutcome::NotFound, ScreenOutcome::Found))
    })
    .await
}

pub async fn comment(
    pool: &database::Pool,
    suggestion: database::types::Uuidv7,
    new: database::queries::designs::NewComment,
) -> Result<database::queries::designs::CommentOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::designs::comment(connection, suggestion, &new).await
    })
    .await
}

pub async fn remove_comment(
    pool: &database::Pool,
    suggestion: database::types::Uuidv7,
    comment: database::types::Uuidv7,
) -> Result<database::queries::designs::CommentOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::designs::remove_comment(connection, suggestion, comment).await
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviseOutcome {
    Run(Box<RunOutcome>),
    NotFound,
    NoSuchVersion,
    NotNew(database::types::loops::SuggestionState),
    BeingStarted,
    NothingToChange,
    TooManyVersions,
}

pub async fn revise(
    pool: &database::Pool,
    suggestion: database::types::Uuidv7,
    version: database::types::Uuidv7,
) -> Result<ReviseOutcome, database::Error> {
    pool.write(async move |connection| {
        let detail = database::queries::suggestions::get(connection, suggestion).await?;
        let Some(detail) = detail else {
            return Ok(ReviseOutcome::NotFound);
        };
        let found = &detail.listed.suggestion;
        if found.state != database::types::loops::SuggestionState::New {
            return Ok(ReviseOutcome::NotNew(found.state));
        }
        let now = connection.now().get();
        if found.handoff_until.is_some_and(|until| until > now) {
            return Ok(ReviseOutcome::BeingStarted);
        }
        let Some((design, version)) = detail
            .design
            .as_ref()
            .and_then(|design| design.version(version).map(|version| (design, version)))
        else {
            return Ok(ReviseOutcome::NoSuchVersion);
        };
        if let Some(open) = design.revision.as_ref().filter(|run| run.finished_at.is_none()) {
            let open = RunOutcome::AlreadyOpen(Box::new(open.clone()));
            return Ok(ReviseOutcome::Run(Box::new(open)));
        }
        let is_commented = design.comments_on(Some(version.id)).next().is_some()
            || design.comments_on(None).next().is_some();
        if !is_commented && crate::designs::stored_findings(&version.findings_json).is_empty() {
            return Ok(ReviseOutcome::NothingToChange);
        }
        let of_option =
            design.versions.iter().filter(|other| other.position == version.position).count();
        if of_option >= usize::from(database::queries::designs::VERSIONS_PER_OPTION_MAX) {
            return Ok(ReviseOutcome::TooManyVersions);
        }
        let asked = database::queries::loops::get_by_id(connection, found.loop_id).await?;
        if asked.paused_at.is_some() {
            return Ok(ReviseOutcome::Run(Box::new(RunOutcome::Paused)));
        }
        let project = database::queries::projects::get_by_id(connection, found.project_id).await?;
        if !project.is_some_and(|project| project.enabled) {
            return Ok(ReviseOutcome::Run(Box::new(RunOutcome::ProjectDisabled)));
        }
        let ask =
            database::queries::analyses::Ask::Revise { loop_id: asked.id, version_id: version.id };
        let manual = database::types::analyses::AnalysisTrigger::Manual;
        Ok(ReviseOutcome::Run(Box::new(enqueue(connection, &asked, ask, manual).await?.into())))
    })
    .await
}

pub async fn dismiss(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    reason: database::types::analyses::AnalystProse,
) -> Result<database::queries::suggestions::AnswerOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::suggestions::dismiss(connection, public_id, &reason).await
    })
    .await
}

pub async fn reflect(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    outcome: database::types::loops::SuggestionOutcome,
    note: Option<database::types::analyses::AnalystProse>,
) -> Result<database::queries::suggestions::AnswerOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::suggestions::reflect(connection, public_id, outcome, note.as_ref()).await
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestState {
    Draft,
    Open,
    Merged,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosingPullRequest {
    pub number: database::types::PositiveInteger,
    pub state: PullRequestState,
    pub merge: Option<Merge>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge {
    pub at: time::OffsetDateTime,
    pub commit: Option<database::types::Commit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedIssue {
    pub is_open: bool,
    pub closed_by: Vec<ClosingPullRequest>,
}

pub type Tracking<'a> = std::pin::Pin<
    Box<dyn Future<Output = Result<TrackedIssue, crate::insights::IssueFetchError>> + Send + 'a>,
>;

pub trait IssueTracker: Send + Sync + 'static {
    fn track_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> Tracking<'a>;
}

#[must_use]
pub fn progress(issue: &TrackedIssue) -> database::queries::suggestions::Progress {
    let latest = |state: PullRequestState| {
        issue.closed_by.iter().filter(|found| found.state == state).map(|found| found.number).max()
    };
    if issue.is_open {
        if let Some(number) = latest(PullRequestState::Open) {
            return database::queries::suggestions::Progress::ReadyForReview(number);
        }
        if let Some(number) = latest(PullRequestState::Draft) {
            return database::queries::suggestions::Progress::InProgress(number);
        }
    }
    match latest(PullRequestState::Merged) {
        Some(number) => database::queries::suggestions::Progress::Merged(number),
        None if issue.is_open => database::queries::suggestions::Progress::Started,
        None => database::queries::suggestions::Progress::Closed,
    }
}

pub(crate) async fn together<T>(
    mut running: Vec<std::pin::Pin<Box<dyn Future<Output = T> + Send + '_>>>,
) -> Vec<T> {
    assert!(running.len() <= TRACKED_TOGETHER_MAX);
    let mut done: Vec<Option<T>> = running.iter().map(|_| None).collect();
    std::future::poll_fn(move |context| {
        for (future, done) in running.iter_mut().zip(&mut done) {
            if done.is_none()
                && let std::task::Poll::Ready(value) = future.as_mut().poll(context)
            {
                *done = Some(value);
            }
        }
        if done.iter().any(Option::is_none) {
            return std::task::Poll::Pending;
        }
        std::task::Poll::Ready(done.iter_mut().filter_map(Option::take).collect())
    })
    .await
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tracked {
    pub read: u32,
    pub moved: u32,
    pub errors: u32,
}

const fn known_state(state: PullRequestState) -> database::types::PullRequestState {
    match state {
        PullRequestState::Draft | PullRequestState::Open => database::types::PullRequestState::Open,
        PullRequestState::Merged => database::types::PullRequestState::Merged,
        PullRequestState::Closed => database::types::PullRequestState::Closed,
    }
}

pub async fn track(
    pool: &database::Pool,
    tracker: &dyn IssueTracker,
) -> Result<Tracked, database::Error> {
    let mut totals = track_suggestions(pool, tracker).await?;
    let followed = follow(pool, tracker).await?;
    totals.read += followed.read;
    totals.moved += followed.moved;
    totals.errors += followed.errors;
    Ok(totals)
}

async fn follow(
    pool: &database::Pool,
    tracker: &dyn IssueTracker,
) -> Result<Tracked, database::Error> {
    let mut totals = Tracked::default();
    let issues = pool
        .read(async move |connection| {
            database::queries::pull_requests::issues_to_follow(connection).await
        })
        .await?;
    let mut seen = Vec::new();
    for few in issues.chunks(TRACKED_TOGETHER_MAX) {
        let asked = few
            .iter()
            .map(|issue| {
                let (owner, repo) = (&issue.github_owner, &issue.github_repo);
                tracker.track_issue(owner, repo, issue.installation_id, issue.number)
            })
            .collect();
        for (issue, answer) in few.iter().zip(together(asked).await) {
            match answer {
                Ok(TrackedIssue { closed_by, .. }) => {
                    totals.read += 1;
                    let pulls = closed_by.into_iter().map(|pull| {
                        (issue.project_id, issue.number, pull.number, known_state(pull.state))
                    });
                    seen.extend(pulls);
                },
                Err(error) => {
                    totals.errors += 1;
                    let (owner, repo) = (&issue.github_owner, &issue.github_repo);
                    tracing::warn!(
                        owner = owner.as_str(),
                        repo = repo.as_str(),
                        issue = *issue.number,
                        %error,
                        "couldn't read the pull requests of an issue"
                    );
                },
            }
        }
    }
    if !seen.is_empty() {
        totals.moved += pool
            .write(async move |connection| {
                let mut moved = 0;
                for (project_id, issue, number, state) in &seen {
                    let changed = database::queries::pull_requests::record_of_issue(
                        connection,
                        *project_id,
                        *issue,
                        *number,
                        *state,
                    )
                    .await?;
                    moved += u32::from(changed);
                }
                Ok(moved)
            })
            .await?;
    }
    Ok(totals)
}

async fn track_suggestions(
    pool: &database::Pool,
    tracker: &dyn IssueTracker,
) -> Result<Tracked, database::Error> {
    let mut totals = Tracked::default();
    let mut after = None;
    for _ in 0..TRACK_PAGES_MAX {
        let page = pool
            .read(async move |connection| {
                database::queries::suggestions::list_tracked(connection, after).await
            })
            .await?;
        let mut answers = Vec::new();
        for few in page.rows().chunks(TRACKED_TOGETHER_MAX) {
            let asked = few
                .iter()
                .map(|listed| {
                    let number = listed.suggestion.issue_number.unwrap_or_else(|| {
                        unreachable!("suggestions_state_machine gives a tracked one its issue")
                    });
                    tracker.track_issue(
                        &listed.github_owner,
                        &listed.github_repo,
                        listed.installation_id,
                        number,
                    )
                })
                .collect();
            for (listed, answer) in few.iter().zip(together(asked).await) {
                match answer {
                    Ok(issue) => {
                        totals.read += 1;
                        answers.push((listed.suggestion.public_id, progress(&issue)));
                    },
                    Err(error) => {
                        totals.errors += 1;
                        tracing::warn!(
                            suggestion = %*listed.suggestion.public_id,
                            %error,
                            "couldn't read the issue of a suggestion"
                        );
                    },
                }
            }
        }
        after = page.rows().last().map(|listed| listed.suggestion.id);
        if !answers.is_empty() {
            totals.moved += pool
                .write(async move |connection| {
                    let mut moved = 0;
                    for (public_id, progress) in &answers {
                        let changed = database::queries::suggestions::track(
                            connection, *public_id, *progress,
                        )
                        .await?;
                        moved += u32::from(changed);
                    }
                    Ok(moved)
                })
                .await?;
        }
        if page.more_after().is_none() {
            return Ok(totals);
        }
    }
    tracing::warn!(read = totals.read, "more suggestions are in flight than one pass follows");
    Ok(totals)
}

#[cfg(test)]
mod tests {
    fn issue(is_open: bool, closed_by: &[(i32, super::PullRequestState)]) -> super::TrackedIssue {
        let closed_by = closed_by
            .iter()
            .map(|(number, state)| super::ClosingPullRequest {
                number: (*number).try_into().unwrap(),
                state: *state,
                merge: None,
            })
            .collect();
        super::TrackedIssue { is_open, closed_by }
    }

    #[test]
    fn a_suggestion_follows_the_pull_requests_that_close_its_issue() {
        let number = |raw: i32| raw.try_into().unwrap();
        let (draft, open) = (super::PullRequestState::Draft, super::PullRequestState::Open);
        let (merged, closed) = (super::PullRequestState::Merged, super::PullRequestState::Closed);
        for (is_open, pulls, expected) in [
            (true, &[][..], database::queries::suggestions::Progress::Started),
            (true, &[(4, closed)], database::queries::suggestions::Progress::Started),
            (true, &[(4, draft)], database::queries::suggestions::Progress::InProgress(number(4))),
            (
                true,
                &[(4, open), (5, draft), (3, merged)],
                database::queries::suggestions::Progress::ReadyForReview(number(4)),
            ),
            (true, &[(4, merged)], database::queries::suggestions::Progress::Merged(number(4))),
            (
                false,
                &[(4, merged), (6, open)],
                database::queries::suggestions::Progress::Merged(number(4)),
            ),
            (false, &[(4, closed)], database::queries::suggestions::Progress::Closed),
            (false, &[], database::queries::suggestions::Progress::Closed),
        ] {
            assert_eq!(super::progress(&issue(is_open, pulls)), expected, "{is_open} {pulls:?}");
        }
    }

    #[test]
    fn a_cadence_runs_once_per_period_and_a_manual_loop_never_by_itself() {
        let now = time::OffsetDateTime::UNIX_EPOCH + time::Duration::days(100);
        let ago = |duration| Some(now - duration);
        let (manual, daily, weekly) = (
            database::types::loops::LoopCadence::Manual,
            database::types::loops::LoopCadence::Daily,
            database::types::loops::LoopCadence::Weekly,
        );
        assert!(!super::is_due(manual, None, now));
        assert!(super::is_due(daily, None, now) && super::is_due(weekly, None, now));
        assert!(super::is_due(daily, ago(time::Duration::DAY), now));
        assert!(!super::is_due(daily, ago(time::Duration::hours(23)), now));
        assert!(super::is_due(weekly, ago(time::Duration::WEEK), now));
        assert!(!super::is_due(weekly, ago(time::Duration::days(6)), now));
    }

    #[tokio::test]
    async fn futures_run_together_and_answer_in_order() {
        let (send, receive) = tokio::sync::oneshot::channel();
        let first = Box::pin(async move { receive.await.unwrap() });
        let second = Box::pin(async move {
            send.send(1).unwrap();
            2
        });
        assert_eq!(super::together(vec![first, second]).await, [1, 2]);
    }
}
