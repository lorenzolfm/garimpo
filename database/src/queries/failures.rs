use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

const RUNS_PER_LOOKUP_MAX: u16 = 1_000;
pub const TREND_DAYS_MAX: u16 = 90;

const ROWS_PER_DAY_MAX: u16 = 2 * (7 + 1);
const TREND_ROWS_MAX: u16 = (TREND_DAYS_MAX + 1) * ROWS_PER_DAY_MAX;

#[expect(clippy::as_conversions, reason = "a u16 widens to a usize, as `From` isn't const")]
const _: () = assert!(ROWS_PER_DAY_MAX as usize == 2 * (crate::types::FailureCause::ALL.len() + 1));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub cause: crate::types::FailureCause,
    pub line: Option<crate::types::NonEmptyText>,
    pub patterns: crate::types::PositiveSmallint,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs)]
pub struct UnreadFailure {
    pub id: crate::types::JobId,
    pub summary_markdown: Option<crate::types::SummaryMarkdown>,
    #[diesel(select_expression = crate::schema::jobs::finished_at.assume_not_null())]
    #[diesel(select_expression_type = diesel::dsl::AssumeNotNull<crate::schema::jobs::finished_at>)]
    pub finished_at: time::OffsetDateTime,
}

pub async fn list_unread(
    connection: &mut crate::ReadConnection<'_>,
    patterns: crate::types::PositiveSmallint,
    since: time::OffsetDateTime,
    limit: std::num::NonZeroU16,
) -> Result<Vec<UnreadFailure>, crate::Error> {
    crate::schema::jobs::table
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Failed))
        .filter(crate::schema::jobs::worker_id.is_not_null())
        .filter(crate::schema::jobs::finished_at.ge(since))
        .filter(
            crate::schema::jobs::failure_patterns
                .is_null()
                .or(crate::schema::jobs::failure_patterns.lt(patterns)),
        )
        .order((crate::schema::jobs::finished_at.desc(), crate::schema::jobs::id.desc()))
        .select(UnreadFailure::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn record_reading(
    connection: &mut crate::WriteConnection<'_>,
    failure: &UnreadFailure,
    reading: &Reading,
) -> Result<bool, crate::Error> {
    diesel::update(crate::schema::jobs::table)
        .filter(crate::schema::jobs::id.eq(failure.id))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Failed))
        .filter(crate::schema::jobs::finished_at.eq(failure.finished_at))
        .set((
            crate::schema::jobs::failure_cause.eq(Some(reading.cause)),
            crate::schema::jobs::failure_line.eq(reading.line.as_ref()),
            crate::schema::jobs::failure_patterns.eq(Some(reading.patterns)),
        ))
        .execute_at_most_one(connection)
        .await
}

pub type RunCauses = std::collections::BTreeMap<crate::types::RunId, crate::types::FailureCause>;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct RunCauseRow {
    id: crate::types::RunId,
    #[diesel(select_expression =
        crate::queries::sql_functions::run_failure_cause(crate::schema::runs::id))]
    #[diesel(select_expression_type =
        crate::queries::sql_functions::run_failure_cause<crate::schema::runs::id>)]
    cause: Option<crate::types::FailureCause>,
}

pub async fn run_causes(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<RunCauses, crate::Error> {
    if run_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    assert!(run_ids.len() <= usize::from(RUNS_PER_LOOKUP_MAX));
    let rows: Vec<RunCauseRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq_any(run_ids))
        .filter(crate::schema::runs::state.eq(crate::types::RunState::Failed))
        .select(RunCauseRow::as_select())
        .load_at_most(connection, RUNS_PER_LOOKUP_MAX)
        .await?;
    Ok(rows.into_iter().filter_map(|row| Some((row.id, row.cause?))).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrendRuns {
    All,
    DefaultBranch,
    PullRequests,
}

#[derive(Debug, Clone, Copy, diesel::query_builder::QueryId)]
struct GroupKey<E>(E);

impl<E: diesel::expression::Expression> diesel::expression::Expression for GroupKey<E> {
    type SqlType = E::SqlType;
}

impl<E, G> diesel::expression::ValidGrouping<G> for GroupKey<E> {
    type IsAggregate = diesel::expression::is_aggregate::Yes;
}

impl<E, QS> diesel::AppearsOnTable<QS> for GroupKey<E>
where
    E: diesel::AppearsOnTable<QS>,
    Self: diesel::expression::Expression,
{
}

impl<E, QS> diesel::SelectableExpression<QS> for GroupKey<E>
where
    E: diesel::SelectableExpression<QS>,
    Self: diesel::AppearsOnTable<QS>,
{
}

impl<E> diesel::query_builder::QueryFragment<diesel::pg::Pg> for GroupKey<E>
where
    E: diesel::query_builder::QueryFragment<diesel::pg::Pg>,
{
    fn walk_ast<'b>(
        &'b self,
        out: diesel::query_builder::AstPass<'_, 'b, diesel::pg::Pg>,
    ) -> diesel::QueryResult<()> {
        self.0.walk_ast(out)
    }
}

type DayKey = GroupKey<crate::queries::sql_functions::utc_day<crate::schema::runs::created_at>>;
type StateKey = GroupKey<crate::schema::runs::state>;
type CauseKey = GroupKey<crate::queries::sql_functions::run_failure_cause<crate::schema::runs::id>>;

fn day_key() -> DayKey {
    GroupKey(crate::queries::sql_functions::utc_day(crate::schema::runs::created_at))
}

const fn state_key() -> StateKey {
    GroupKey(crate::schema::runs::state)
}

fn cause_key() -> CauseKey {
    GroupKey(crate::queries::sql_functions::run_failure_cause(crate::schema::runs::id))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinishedRuns {
    pub day: time::Date,
    pub ending: RunEnding,
    pub runs: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnding {
    Succeeded,
    Failed { cause: Option<crate::types::FailureCause> },
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct FinishedRunsRow {
    #[diesel(select_expression = day_key(), select_expression_type = DayKey)]
    day: time::Date,
    #[diesel(select_expression = state_key(), select_expression_type = StateKey)]
    state: crate::types::RunState,
    #[diesel(select_expression = cause_key(), select_expression_type = CauseKey)]
    cause: Option<crate::types::FailureCause>,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::CountStar)]
    runs: i64,
}

pub async fn count_finished_runs(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    which: TrendRuns,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> Result<Vec<FinishedRuns>, crate::Error> {
    assert!(to >= from);
    assert!(to - from <= time::Duration::days(i64::from(TREND_DAYS_MAX)));
    let mut query = crate::schema::runs::table
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::runs::created_at.ge(from))
        .filter(crate::schema::runs::created_at.lt(to))
        .filter(
            crate::schema::runs::state
                .eq_any([crate::types::RunState::Succeeded, crate::types::RunState::Failed]),
        )
        .group_by((day_key(), state_key(), cause_key()))
        .select(FinishedRunsRow::as_select())
        .order((day_key().asc(), state_key().asc(), cause_key().asc()))
        .into_boxed();
    if let Some(project_id) = project_id {
        query = query.filter(crate::schema::runs::project_id.eq(project_id));
    }
    query = match which {
        TrendRuns::All => query,
        TrendRuns::DefaultBranch => query.filter(crate::schema::runs::ref_name.eq(
            crate::queries::sql_functions::branch_ref(
                "refs/heads/",
                crate::schema::projects::default_branch,
            ),
        )),
        TrendRuns::PullRequests => query.filter(
            crate::schema::runs::trigger_event.eq(crate::types::RunTriggerEvent::PullRequest),
        ),
    };
    let rows: Vec<FinishedRunsRow> = query.load_at_most(connection, TREND_ROWS_MAX).await?;
    Ok(rows
        .into_iter()
        .map(|row| FinishedRuns {
            day: row.day,
            ending: if row.state == crate::types::RunState::Failed {
                RunEnding::Failed { cause: row.cause }
            } else {
                assert_eq!(row.state, crate::types::RunState::Succeeded);
                RunEnding::Succeeded
            },
            runs: u64::try_from(row.runs).unwrap_or_else(|_| unreachable!("a count")),
        })
        .collect())
}
