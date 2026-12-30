use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LOOPS_PER_PROJECT_MAX: u16 = 20;
pub const CONTEXT_ITEMS_PER_PROJECT_MAX: u16 = 20;
pub const ACTIVE_LOOPS_MAX: u16 = 1_000;
pub const RUNS_LISTED_MAX: u16 = 20;

const _: () = assert!(LOOPS_PER_PROJECT_MAX <= ACTIVE_LOOPS_MAX);

const fn nonzero(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(value) => value,
        None => unreachable!(),
    }
}

#[expect(clippy::struct_excessive_bools, reason = "each is one column of loops, set by itself")]
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::loops)]
pub struct LoopReads {
    pub reads_runs: bool,
    pub reads_job_logs: bool,
    pub reads_tests: bool,
    pub reads_signals: bool,
    pub reads_insights: bool,
}

impl LoopSettings {
    #[must_use]
    pub const fn has_evidence(&self) -> bool {
        self.page_url.is_some() || !self.tour.is_empty() || self.reads.give_evidence()
    }
}

impl LoopReads {
    #[must_use]
    pub const fn allows(self, read: crate::types::loops::LoopRead) -> bool {
        match read {
            crate::types::loops::LoopRead::Runs => self.reads_runs,
            crate::types::loops::LoopRead::JobLogs => self.reads_job_logs,
            crate::types::loops::LoopRead::Tests => self.reads_tests,
            crate::types::loops::LoopRead::Signals => self.reads_signals,
            crate::types::loops::LoopRead::Insights => self.reads_insights,
        }
    }

    #[must_use]
    pub const fn with(mut self, read: crate::types::loops::LoopRead) -> Self {
        match read {
            crate::types::loops::LoopRead::Runs => self.reads_runs = true,
            crate::types::loops::LoopRead::JobLogs => self.reads_job_logs = true,
            crate::types::loops::LoopRead::Tests => self.reads_tests = true,
            crate::types::loops::LoopRead::Signals => self.reads_signals = true,
            crate::types::loops::LoopRead::Insights => self.reads_insights = true,
        }
        self
    }

    #[must_use]
    pub const fn give_evidence(self) -> bool {
        self.reads_runs || self.reads_tests || self.reads_signals
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::loops)]
pub struct Loop {
    pub id: crate::types::LoopId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub name: crate::types::loops::LoopName,
    pub objective: crate::types::analyses::AnalystProse,
    pub cadence: crate::types::loops::LoopCadence,
    #[diesel(embed)]
    pub reads: LoopReads,
    pub runs_per_week_max: crate::types::PositiveSmallint,
    pub tokens_per_week_max: crate::types::PositiveBigint,
    pub page_url: Option<crate::types::loops::ContextUrl>,
    pub template: Option<crate::types::loops::LoopTemplate>,
    #[diesel(column_name = tour_json)]
    pub tour: crate::types::loops::Tour,
    pub paused_at: Option<time::OffsetDateTime>,
    pub created_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopSettings {
    pub name: crate::types::loops::LoopName,
    pub objective: crate::types::analyses::AnalystProse,
    pub cadence: crate::types::loops::LoopCadence,
    pub reads: LoopReads,
    pub runs_per_week_max: crate::types::PositiveSmallint,
    pub tokens_per_week_max: crate::types::PositiveBigint,
    pub page_url: Option<crate::types::loops::ContextUrl>,
    pub template: Option<crate::types::loops::LoopTemplate>,
    pub tour: crate::types::loops::Tour,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveLoopOutcome {
    Saved(Box<Loop>),
    NameTaken,
    TooMany,
}

async fn is_name_taken(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    name: &crate::types::loops::LoopName,
    by_other_than: Option<crate::types::LoopId>,
) -> Result<bool, crate::Error> {
    let found: Option<crate::types::LoopId> = crate::schema::loops::table
        .filter(crate::schema::loops::project_id.eq(project_id))
        .filter(crate::schema::loops::name.eq(name))
        .select(crate::schema::loops::id)
        .load_at_most_one(connection)
        .await?;
    Ok(found.is_some() && found != by_other_than)
}

pub async fn create(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    new: &LoopSettings,
) -> Result<SaveLoopOutcome, crate::Error> {
    assert!(new.has_evidence());
    assert!(new.page_url.is_none() || new.tour.is_empty());
    if is_name_taken(connection, project_id, &new.name, None).await? {
        return Ok(SaveLoopOutcome::NameTaken);
    }
    let count: i64 = crate::schema::loops::table
        .filter(crate::schema::loops::project_id.eq(project_id))
        .count()
        .load_one(connection)
        .await?;
    if count >= i64::from(LOOPS_PER_PROJECT_MAX) {
        return Ok(SaveLoopOutcome::TooMany);
    }
    let now = connection.now();
    let row: Loop = diesel::insert_into(crate::schema::loops::table)
        .values((
            crate::schema::loops::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::loops::project_id.eq(project_id),
            crate::schema::loops::name.eq(&new.name),
            crate::schema::loops::objective.eq(&new.objective),
            crate::schema::loops::cadence.eq(new.cadence),
            crate::schema::loops::reads_runs.eq(new.reads.reads_runs),
            crate::schema::loops::reads_job_logs.eq(new.reads.reads_job_logs),
            crate::schema::loops::reads_tests.eq(new.reads.reads_tests),
            crate::schema::loops::reads_signals.eq(new.reads.reads_signals),
            crate::schema::loops::reads_insights.eq(new.reads.reads_insights),
            crate::schema::loops::runs_per_week_max.eq(new.runs_per_week_max),
            crate::schema::loops::tokens_per_week_max.eq(new.tokens_per_week_max),
            crate::schema::loops::page_url.eq(new.page_url.as_ref()),
            crate::schema::loops::template.eq(new.template.as_ref()),
            crate::schema::loops::tour_json.eq(&new.tour),
            crate::schema::loops::created_at.eq(now),
            crate::schema::loops::updated_at.eq(now),
        ))
        .returning(Loop::as_returning())
        .get_one(connection)
        .await
        .map_err(|error| crate::queries::retried_on(error, &["loops_name_unique"]))?;
    Ok(SaveLoopOutcome::Saved(Box::new(row)))
}

pub async fn update(
    connection: &mut crate::WriteConnection<'_>,
    found: &Loop,
    new: &LoopSettings,
) -> Result<SaveLoopOutcome, crate::Error> {
    assert!(new.has_evidence());
    assert!(new.page_url.is_none() || new.tour.is_empty());
    if is_name_taken(connection, found.project_id, &new.name, Some(found.id)).await? {
        return Ok(SaveLoopOutcome::NameTaken);
    }
    let now = connection.now();
    let row: Loop =
        diesel::update(crate::schema::loops::table.filter(crate::schema::loops::id.eq(found.id)))
            .set((
                crate::schema::loops::name.eq(&new.name),
                crate::schema::loops::objective.eq(&new.objective),
                crate::schema::loops::cadence.eq(new.cadence),
                crate::schema::loops::reads_runs.eq(new.reads.reads_runs),
                crate::schema::loops::reads_job_logs.eq(new.reads.reads_job_logs),
                crate::schema::loops::reads_tests.eq(new.reads.reads_tests),
                crate::schema::loops::reads_signals.eq(new.reads.reads_signals),
                crate::schema::loops::reads_insights.eq(new.reads.reads_insights),
                crate::schema::loops::runs_per_week_max.eq(new.runs_per_week_max),
                crate::schema::loops::tokens_per_week_max.eq(new.tokens_per_week_max),
                crate::schema::loops::page_url.eq(new.page_url.as_ref()),
                crate::schema::loops::tour_json.eq(&new.tour),
                crate::schema::loops::updated_at.eq(now),
            ))
            .returning(Loop::as_returning())
            .get_one(connection)
            .await
            .map_err(|error| crate::queries::retried_on(error, &["loops_name_unique"]))?;
    Ok(SaveLoopOutcome::Saved(Box::new(row)))
}

pub async fn set_paused(
    connection: &mut crate::WriteConnection<'_>,
    found: &Loop,
    paused: bool,
) -> Result<(), crate::Error> {
    if found.paused_at.is_some() == paused {
        return Ok(());
    }
    let now = connection.now().get();
    diesel::update(crate::schema::loops::table.filter(crate::schema::loops::id.eq(found.id)))
        .set((
            crate::schema::loops::paused_at.eq(paused.then_some(now)),
            crate::schema::loops::updated_at.eq(now),
        ))
        .execute_one(connection)
        .await
}

pub async fn get(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<Loop>, crate::Error> {
    crate::schema::loops::table
        .filter(crate::schema::loops::public_id.eq(public_id))
        .select(Loop::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_by_id(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::LoopId,
) -> Result<Loop, crate::Error> {
    crate::schema::loops::table
        .filter(crate::schema::loops::id.eq(id))
        .select(Loop::as_select())
        .load_one(connection)
        .await
}

pub async fn list_for_project(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<Loop>, crate::Error> {
    crate::schema::loops::table
        .filter(crate::schema::loops::project_id.eq(project_id))
        .order(crate::schema::loops::id.asc())
        .select(Loop::as_select())
        .load_up_to(connection, const { nonzero(LOOPS_PER_PROJECT_MAX) })
        .await
}

pub async fn list_for_enabled_projects(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<Loop>, crate::Error> {
    crate::schema::loops::table
        .inner_join(crate::schema::projects::table)
        .filter(crate::schema::projects::enabled.eq(true))
        .order(crate::schema::loops::id.asc())
        .select(Loop::as_select())
        .load_up_to(connection, const { nonzero(ACTIVE_LOOPS_MAX) })
        .await
}

pub async fn list_on_a_cadence(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<Loop>, crate::Error> {
    crate::schema::loops::table
        .inner_join(crate::schema::projects::table)
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(crate::schema::loops::paused_at.is_null())
        .filter(crate::schema::loops::cadence.ne(crate::types::loops::LoopCadence::Manual))
        .order(crate::schema::loops::id.asc())
        .select(Loop::as_select())
        .load_up_to(connection, const { nonzero(ACTIVE_LOOPS_MAX) })
        .await
}

pub async fn list_runs(
    connection: &mut crate::ReadConnection<'_>,
    loop_id: crate::types::LoopId,
    limit: std::num::NonZeroU16,
) -> Result<Vec<crate::queries::analyses::Analysis>, crate::Error> {
    assert!(limit.get() <= RUNS_LISTED_MAX);
    crate::schema::analyses::table
        .filter(crate::schema::analyses::loop_id.eq(Some(loop_id)))
        .filter(crate::schema::analyses::kind.eq(crate::types::analyses::AnalysisKind::Suggest))
        .order(crate::schema::analyses::id.desc())
        .select(crate::queries::analyses::Analysis::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn last_runs_for_loops(
    connection: &mut crate::ReadConnection<'_>,
    loop_ids: &[crate::types::LoopId],
) -> Result<
    std::collections::BTreeMap<crate::types::LoopId, crate::queries::analyses::Analysis>,
    crate::Error,
> {
    assert!(loop_ids.len() <= usize::from(ACTIVE_LOOPS_MAX));
    if loop_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let count = u16::try_from(loop_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by ACTIVE_LOOPS_MAX"));
    let rows = crate::schema::analyses::table
        .filter(crate::schema::analyses::loop_id.eq_any(loop_ids))
        .filter(crate::schema::analyses::kind.eq(crate::types::analyses::AnalysisKind::Suggest))
        .distinct_on(crate::schema::analyses::loop_id)
        .order((crate::schema::analyses::loop_id.asc(), crate::schema::analyses::id.desc()))
        .select(crate::queries::analyses::Analysis::as_select())
        .load_at_most(connection, count)
        .await?;
    let mut by_loop = std::collections::BTreeMap::new();
    for row in rows {
        let Some(loop_id) = row.loop_id else {
            unreachable!("filtered by loop_id = ANY($1)");
        };
        assert!(by_loop.insert(loop_id, row).is_none(), "distinct on loop_id");
    }
    assert!(by_loop.len() <= loop_ids.len());
    Ok(by_loop)
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::analyses)]
struct LoopLastRunRequestedAt {
    loop_id: Option<crate::types::LoopId>,
    requested_at: time::OffsetDateTime,
}

pub async fn last_run_requested_at_for_loops(
    connection: &mut crate::ReadConnection<'_>,
    loop_ids: &[crate::types::LoopId],
) -> Result<std::collections::BTreeMap<crate::types::LoopId, time::OffsetDateTime>, crate::Error> {
    assert!(loop_ids.len() <= usize::from(ACTIVE_LOOPS_MAX));
    if loop_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let count = u16::try_from(loop_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by ACTIVE_LOOPS_MAX"));
    let rows: Vec<LoopLastRunRequestedAt> = crate::schema::analyses::table
        .filter(crate::schema::analyses::loop_id.eq_any(loop_ids))
        .filter(crate::schema::analyses::kind.eq(crate::types::analyses::AnalysisKind::Suggest))
        .distinct_on(crate::schema::analyses::loop_id)
        .order((crate::schema::analyses::loop_id.asc(), crate::schema::analyses::id.desc()))
        .select(LoopLastRunRequestedAt::as_select())
        .load_at_most(connection, count)
        .await?;
    let mut by_loop = std::collections::BTreeMap::new();
    for row in rows {
        let Some(loop_id) = row.loop_id else {
            unreachable!("filtered by loop_id = ANY($1)");
        };
        assert!(by_loop.insert(loop_id, row.requested_at).is_none(), "distinct on loop_id");
    }
    assert!(by_loop.len() <= loop_ids.len());
    Ok(by_loop)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Used {
    pub runs: u32,
    pub tokens: u64,
    pub cost_microusd: Option<u64>,
}

type InputTokensSum =
    database_schema::sql_functions::sum_non_negative_bigint<crate::schema::analyses::input_tokens>;
type OutputTokensSum =
    database_schema::sql_functions::sum_non_negative_bigint<crate::schema::analyses::output_tokens>;
type CostMicrousdSum = database_schema::sql_functions::sum_nullable_non_negative_bigint<
    crate::schema::analyses::cost_microusd,
>;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::analyses)]
struct LoopUseRow {
    loop_id: Option<crate::types::LoopId>,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    runs: i64,
    #[diesel(
        select_expression = database_schema::sql_functions::sum_non_negative_bigint(
            crate::schema::analyses::input_tokens
        )
    )]
    #[diesel(select_expression_type = InputTokensSum)]
    input_tokens: Option<diesel::pg::data_types::PgNumeric>,
    #[diesel(
        select_expression = database_schema::sql_functions::sum_non_negative_bigint(
            crate::schema::analyses::output_tokens
        )
    )]
    #[diesel(select_expression_type = OutputTokensSum)]
    output_tokens: Option<diesel::pg::data_types::PgNumeric>,
    #[diesel(
        select_expression = database_schema::sql_functions::sum_nullable_non_negative_bigint(
            crate::schema::analyses::cost_microusd
        )
    )]
    #[diesel(select_expression_type = CostMicrousdSum)]
    cost_microusd: Option<diesel::pg::data_types::PgNumeric>,
}

pub async fn used_since_for_loops(
    connection: &mut crate::ReadConnection<'_>,
    loop_ids: &[crate::types::LoopId],
    since: time::OffsetDateTime,
) -> Result<std::collections::BTreeMap<crate::types::LoopId, Used>, crate::Error> {
    assert!(loop_ids.len() <= usize::from(ACTIVE_LOOPS_MAX));
    if loop_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let count = u16::try_from(loop_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by ACTIVE_LOOPS_MAX"));
    let never_ran = crate::schema::analyses::state
        .eq(crate::types::analyses::AnalysisState::Cancelled)
        .and(crate::schema::analyses::analyst_id.is_null());
    let rows: Vec<LoopUseRow> = crate::schema::analyses::table
        .filter(crate::schema::analyses::loop_id.eq_any(loop_ids))
        .filter(crate::schema::analyses::requested_at.gt(since))
        .filter(diesel::dsl::not(never_ran))
        .group_by(crate::schema::analyses::loop_id)
        .select(LoopUseRow::as_select())
        .load_at_most(connection, count)
        .await?;
    let mut by_loop = std::collections::BTreeMap::new();
    for row in rows {
        let Some(loop_id) = row.loop_id else {
            unreachable!("filtered by loop_id = ANY($1)");
        };
        assert!(row.runs >= 1, "GROUP BY count(*) is positive: {}", row.runs);
        let runs = u32::try_from(row.runs).unwrap_or(u32::MAX);
        let Some(input_tokens) = row.input_tokens else {
            unreachable!("SUM(NOT NULL input_tokens) over a non-empty group is non-null");
        };
        let Some(output_tokens) = row.output_tokens else {
            unreachable!("SUM(NOT NULL output_tokens) over a non-empty group is non-null");
        };
        let input_tokens =
            database_schema::sql_functions::pg_numeric_to_u64_saturating(input_tokens);
        let output_tokens =
            database_schema::sql_functions::pg_numeric_to_u64_saturating(output_tokens);
        let cost_microusd =
            row.cost_microusd.map(database_schema::sql_functions::pg_numeric_to_u64_saturating);
        let used = Used { runs, tokens: input_tokens.saturating_add(output_tokens), cost_microusd };
        assert!(by_loop.insert(loop_id, used).is_none(), "grouped by loop_id");
    }
    assert!(by_loop.len() <= loop_ids.len());
    Ok(by_loop)
}

pub async fn used_since(
    connection: &mut crate::ReadConnection<'_>,
    loop_id: crate::types::LoopId,
    since: time::OffsetDateTime,
) -> Result<Used, crate::Error> {
    let mut used = used_since_for_loops(connection, &[loop_id], since).await?;
    let found = used.remove(&loop_id).unwrap_or_default();
    assert!(used.is_empty());
    Ok(found)
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
pub struct ProjectRepo {
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub installation_id: Option<crate::types::PositiveBigint>,
    pub default_branch: crate::types::NonEmptyText,
}

pub async fn project_repo(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<ProjectRepo, crate::Error> {
    crate::schema::projects::table
        .find(project_id)
        .select(ProjectRepo::as_select())
        .load_one(connection)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::project_context_items)]
struct ContextRow {
    public_id: crate::types::Uuidv7,
    kind: crate::types::loops::ContextKind,
    title: crate::types::loops::LoopName,
    url: Option<crate::types::loops::ContextUrl>,
    body: Option<crate::types::loops::LoopText>,
    file_path: Option<crate::types::loops::ContextFilePath>,
    as_instruction: Option<crate::types::Tautology>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextItem {
    pub public_id: crate::types::Uuidv7,
    pub title: crate::types::loops::LoopName,
    pub content: NewContext,
}

impl TryFrom<ContextRow> for ContextItem {
    type Error = crate::Error;

    fn try_from(row: ContextRow) -> Result<Self, Self::Error> {
        let content = match (row.kind, row.url, row.body, row.file_path, row.as_instruction) {
            (crate::types::loops::ContextKind::Link, Some(url), body, None, None) => {
                NewContext::Link { url, body }
            },
            (crate::types::loops::ContextKind::Note, None, Some(body), None, None) => {
                NewContext::Note(body)
            },
            (crate::types::loops::ContextKind::Instruction, None, Some(body), None, None) => {
                NewContext::Instruction(body)
            },
            (crate::types::loops::ContextKind::DesignSystem, Some(url), Some(body), None, None) => {
                NewContext::DesignSystem { url, body }
            },
            (
                crate::types::loops::ContextKind::RepoFile,
                None,
                body,
                Some(file_path),
                as_instruction,
            ) => NewContext::RepoFile { file_path, as_instruction: as_instruction.is_some(), body },
            _ => {
                return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!("project_context_items row {} violates fields_by_kind", *row.public_id)
                        .into(),
                )));
            },
        };
        Ok(Self { public_id: row.public_id, title: row.title, content })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewContext {
    Link {
        url: crate::types::loops::ContextUrl,
        body: Option<crate::types::loops::LoopText>,
    },
    Note(crate::types::loops::LoopText),
    Instruction(crate::types::loops::LoopText),
    DesignSystem {
        url: crate::types::loops::ContextUrl,
        body: crate::types::loops::LoopText,
    },
    RepoFile {
        file_path: crate::types::loops::ContextFilePath,
        as_instruction: bool,
        body: Option<crate::types::loops::LoopText>,
    },
}

impl NewContext {
    #[must_use]
    pub const fn kind(&self) -> crate::types::loops::ContextKind {
        match self {
            Self::Link { .. } => crate::types::loops::ContextKind::Link,
            Self::Note(_) => crate::types::loops::ContextKind::Note,
            Self::Instruction(_) => crate::types::loops::ContextKind::Instruction,
            Self::DesignSystem { .. } => crate::types::loops::ContextKind::DesignSystem,
            Self::RepoFile { .. } => crate::types::loops::ContextKind::RepoFile,
        }
    }

    #[must_use]
    pub const fn url(&self) -> Option<&crate::types::loops::ContextUrl> {
        match self {
            Self::Link { url, .. } | Self::DesignSystem { url, .. } => Some(url),
            Self::Note(_) | Self::Instruction(_) | Self::RepoFile { .. } => None,
        }
    }

    #[must_use]
    pub const fn body(&self) -> Option<&crate::types::loops::LoopText> {
        match self {
            Self::Link { body, .. } | Self::RepoFile { body, .. } => body.as_ref(),
            Self::Note(body) | Self::Instruction(body) | Self::DesignSystem { body, .. } => {
                Some(body)
            },
        }
    }

    #[must_use]
    pub const fn file_path(&self) -> Option<&crate::types::loops::ContextFilePath> {
        match self {
            Self::RepoFile { file_path, .. } => Some(file_path),
            Self::Link { .. }
            | Self::Note(_)
            | Self::Instruction(_)
            | Self::DesignSystem { .. } => None,
        }
    }

    #[must_use]
    pub const fn as_instruction(&self) -> bool {
        match self {
            Self::RepoFile { as_instruction, .. } => *as_instruction,
            Self::Link { .. }
            | Self::Note(_)
            | Self::Instruction(_)
            | Self::DesignSystem { .. } => false,
        }
    }

    const fn as_instruction_tautology(&self) -> Option<crate::types::Tautology> {
        if self.as_instruction() { Some(crate::types::Tautology) } else { None }
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddContextOutcome {
    Added(ContextItem),
    TooMany,
}

pub async fn add_context(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    title: &crate::types::loops::LoopName,
    new: &NewContext,
) -> Result<AddContextOutcome, crate::Error> {
    let count: i64 = crate::schema::project_context_items::table
        .filter(crate::schema::project_context_items::project_id.eq(project_id))
        .count()
        .load_one(connection)
        .await?;
    if count >= i64::from(CONTEXT_ITEMS_PER_PROJECT_MAX) {
        return Ok(AddContextOutcome::TooMany);
    }
    let now = connection.now();
    let row = diesel::insert_into(crate::schema::project_context_items::table)
        .values((
            crate::schema::project_context_items::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::project_context_items::project_id.eq(project_id),
            crate::schema::project_context_items::kind.eq(new.kind()),
            crate::schema::project_context_items::title.eq(title),
            crate::schema::project_context_items::url.eq(new.url()),
            crate::schema::project_context_items::body.eq(new.body()),
            crate::schema::project_context_items::file_path.eq(new.file_path()),
            crate::schema::project_context_items::as_instruction.eq(new.as_instruction_tautology()),
            crate::schema::project_context_items::created_at.eq(now),
        ))
        .returning(ContextRow::as_returning())
        .get_one(connection)
        .await?;
    Ok(AddContextOutcome::Added(ContextItem::try_from(row)?))
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateContextOutcome {
    Updated(ContextItem),
    NotFound,
    ReadOnly,
}

pub async fn update_context(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    title: &crate::types::loops::LoopName,
    new: &NewContext,
) -> Result<UpdateContextOutcome, crate::Error> {
    if new.kind() == crate::types::loops::ContextKind::DesignSystem {
        return Ok(UpdateContextOutcome::ReadOnly);
    }
    let updated: Option<ContextRow> = diesel::update(
        crate::schema::project_context_items::table
            .filter(crate::schema::project_context_items::public_id.eq(public_id))
            .filter(
                crate::schema::project_context_items::kind
                    .ne(crate::types::loops::ContextKind::DesignSystem),
            ),
    )
    .set((
        crate::schema::project_context_items::kind.eq(new.kind()),
        crate::schema::project_context_items::title.eq(title),
        crate::schema::project_context_items::url.eq(new.url()),
        crate::schema::project_context_items::body.eq(new.body()),
        crate::schema::project_context_items::file_path.eq(new.file_path()),
        crate::schema::project_context_items::as_instruction.eq(new.as_instruction_tautology()),
    ))
    .returning(ContextRow::as_returning())
    .get_at_most_one(connection)
    .await?;
    if let Some(row) = updated {
        return Ok(UpdateContextOutcome::Updated(ContextItem::try_from(row)?));
    }
    let existing_kind: Option<crate::types::loops::ContextKind> =
        crate::schema::project_context_items::table
            .filter(crate::schema::project_context_items::public_id.eq(public_id))
            .select(crate::schema::project_context_items::kind)
            .load_at_most_one(connection)
            .await?;
    match existing_kind {
        None => Ok(UpdateContextOutcome::NotFound),
        Some(crate::types::loops::ContextKind::DesignSystem) => Ok(UpdateContextOutcome::ReadOnly),
        Some(_) => unreachable!("non-design_system context row was matched by update"),
    }
}

pub async fn refresh_design_system(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    title: &crate::types::loops::LoopName,
    url: &crate::types::loops::ContextUrl,
    body: &crate::types::loops::LoopText,
) -> Result<(), crate::Error> {
    let kept = list_context(connection, project_id).await?;
    let same = |item: &&ContextItem| {
        matches!(
            &item.content,
            NewContext::DesignSystem { url: existing_url, .. } if existing_url == url
        )
    };
    if let Some(item) = kept.iter().find(same) {
        return diesel::update(
            crate::schema::project_context_items::table
                .filter(crate::schema::project_context_items::public_id.eq(item.public_id)),
        )
        .set(crate::schema::project_context_items::body.eq(Some(body)))
        .execute_one(connection)
        .await;
    }
    let new = NewContext::DesignSystem { url: url.clone(), body: body.clone() };
    match add_context(connection, project_id, title, &new).await? {
        AddContextOutcome::Added(_) | AddContextOutcome::TooMany => Ok(()),
    }
}

pub async fn remove_context(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<bool, crate::Error> {
    let removed = diesel::delete(
        crate::schema::project_context_items::table
            .filter(crate::schema::project_context_items::public_id.eq(public_id)),
    )
    .execute_at_most_one(connection)
    .await?;
    Ok(removed)
}

pub async fn list_context(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<ContextItem>, crate::Error> {
    let rows = crate::schema::project_context_items::table
        .filter(crate::schema::project_context_items::project_id.eq(project_id))
        .order(crate::schema::project_context_items::id.asc())
        .select(ContextRow::as_select())
        .load_up_to(connection, const { nonzero(CONTEXT_ITEMS_PER_PROJECT_MAX) })
        .await?;
    rows.into_iter().map(ContextItem::try_from).collect()
}
