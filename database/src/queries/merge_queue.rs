use crate::Run as _;
use diesel::expression::IntoSql as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

const FIRST_PLACE: i16 = 1;

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "a checked narrowing in const, where TryFrom is not const"
)]
const fn rows_max(limit: usize) -> u16 {
    assert!(limit <= u16::MAX as usize);
    limit as u16
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub state: merge_queue::LineState,
    pub updated_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::merge_queue_lines)]
struct LineRow {
    main_moves_in_a_row: Option<crate::types::NonNegativeSmallint>,
    pause_cause: Option<crate::types::merge_queue::PauseCause>,
    updated_at: time::OffsetDateTime,
}

impl LineRow {
    fn line(&self) -> Line {
        let main_moves = self
            .main_moves_in_a_row
            .and_then(|count| u32::try_from(*count).ok())
            .and_then(merge_queue::MainMoves::new);
        let state = match (main_moves, self.pause_cause) {
            (Some(main_moves_in_a_row), None) => {
                merge_queue::LineState::Running { main_moves_in_a_row }
            },
            (None, Some(cause)) => merge_queue::LineState::Paused(cause.into()),
            (Some(_), Some(_)) | (None, None) => {
                unreachable!("a line runs below the limit of moves, or is paused")
            },
        };
        Line { state, updated_at: self.updated_at }
    }
}

fn state_columns(
    state: merge_queue::LineState,
) -> (Option<crate::types::NonNegativeSmallint>, Option<crate::types::merge_queue::PauseCause>) {
    match state {
        merge_queue::LineState::Running { main_moves_in_a_row } => {
            let count = i16::try_from(main_moves_in_a_row.count())
                .ok()
                .and_then(|count| crate::types::NonNegativeSmallint::try_from(count).ok())
                .unwrap_or_else(|| unreachable!("{main_moves_in_a_row:?} is below its limit"));
            (Some(count), None)
        },
        merge_queue::LineState::Paused(cause) => (None, Some(cause.into())),
    }
}

pub async fn open_line(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Line, crate::Error> {
    let now = connection.now();
    let (main_moves, pause_cause) = state_columns(merge_queue::LineState::STARTED);
    diesel::insert_into(crate::schema::merge_queue_lines::table)
        .values((
            crate::schema::merge_queue_lines::project_id.eq(project_id),
            crate::schema::merge_queue_lines::main_moves_in_a_row.eq(main_moves),
            crate::schema::merge_queue_lines::pause_cause.eq(pause_cause),
            crate::schema::merge_queue_lines::created_at.eq(now),
            crate::schema::merge_queue_lines::updated_at.eq(now),
        ))
        .on_conflict_do_nothing()
        .execute_at_most_one(connection)
        .await?;
    load_line(connection, project_id).await
}

async fn load_line(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Line, crate::Error> {
    let row: LineRow = crate::schema::merge_queue_lines::table
        .filter(crate::schema::merge_queue_lines::project_id.eq(project_id))
        .select(LineRow::as_select())
        .load_one(connection)
        .await?;
    Ok(row.line())
}

pub async fn find_line(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Option<Line>, crate::Error> {
    let row: Option<LineRow> = crate::schema::merge_queue_lines::table
        .filter(crate::schema::merge_queue_lines::project_id.eq(project_id))
        .select(LineRow::as_select())
        .load_at_most_one(connection)
        .await?;
    Ok(row.as_ref().map(LineRow::line))
}

pub async fn record_event(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    event: merge_queue::LineEvent,
) -> Result<merge_queue::LineState, crate::Error> {
    let before = load_line(connection, project_id).await?.state;
    let after = before.after(event);
    if after == before {
        return Ok(after);
    }
    let (main_moves, pause_cause) = state_columns(after);
    let now = connection.now();
    diesel::update(
        crate::schema::merge_queue_lines::table
            .filter(crate::schema::merge_queue_lines::project_id.eq(project_id)),
    )
    .set((
        crate::schema::merge_queue_lines::main_moves_in_a_row.eq(main_moves),
        crate::schema::merge_queue_lines::pause_cause.eq(pause_cause),
        crate::schema::merge_queue_lines::updated_at.eq(now),
    ))
    .execute_one(connection)
    .await?;
    Ok(after)
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::merge_queue_entries)]
pub struct WaitingEntry {
    pub id: crate::types::MergeQueueEntryId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub pr_number: crate::types::PositiveInteger,
    pub head_sha: crate::types::Commit,
    #[diesel(select_expression = crate::schema::merge_queue_entries::place.assume_not_null())]
    pub place: i16,
    pub joined_at: time::OffsetDateTime,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinOutcome {
    Joined(WaitingEntry),
    AlreadyWaits(WaitingEntry),
    LineFull,
}

pub async fn join(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    pr_number: crate::types::PositiveInteger,
    head_sha: crate::types::Commit,
) -> Result<JoinOutcome, crate::Error> {
    if let Some(entry) = find_waiting(connection, project_id, pr_number).await? {
        return Ok(JoinOutcome::AlreadyWaits(entry));
    }
    let last: Option<i16> = crate::schema::merge_queue_entries::table
        .filter(crate::schema::merge_queue_entries::project_id.eq(project_id))
        .select(diesel::dsl::max(crate::schema::merge_queue_entries::place))
        .load_one(connection)
        .await?;
    let place = last.map_or(FIRST_PLACE, |last| last + 1);
    if usize::try_from(place).is_ok_and(|place| place > merge_queue::LINE_ENTRIES_MAX) {
        return Ok(JoinOutcome::LineFull);
    }
    let now = connection.now();
    let entry = diesel::insert_into(crate::schema::merge_queue_entries::table)
        .values((
            crate::schema::merge_queue_entries::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::merge_queue_entries::project_id.eq(project_id),
            crate::schema::merge_queue_entries::pr_number.eq(pr_number),
            crate::schema::merge_queue_entries::head_sha.eq(head_sha),
            crate::schema::merge_queue_entries::place.eq(place),
            crate::schema::merge_queue_entries::joined_at.eq(now),
        ))
        .returning(WaitingEntry::as_returning())
        .get_one(connection)
        .await
        .map_err(|error| {
            crate::queries::retried_on(
                error,
                &["merge_queue_entries_one_per_pull_request", "merge_queue_entries_place_unique"],
            )
        })?;
    Ok(JoinOutcome::Joined(entry))
}

pub async fn find_waiting(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    pr_number: crate::types::PositiveInteger,
) -> Result<Option<WaitingEntry>, crate::Error> {
    crate::schema::merge_queue_entries::table
        .filter(crate::schema::merge_queue_entries::project_id.eq(project_id))
        .filter(crate::schema::merge_queue_entries::pr_number.eq(pr_number))
        .filter(crate::schema::merge_queue_entries::left_reason.is_null())
        .select(WaitingEntry::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list_waiting(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<WaitingEntry>, crate::Error> {
    crate::schema::merge_queue_entries::table
        .filter(crate::schema::merge_queue_entries::project_id.eq(project_id))
        .filter(crate::schema::merge_queue_entries::left_reason.is_null())
        .order(crate::schema::merge_queue_entries::place.asc())
        .select(WaitingEntry::as_select())
        .load_at_most(connection, const { rows_max(merge_queue::LINE_ENTRIES_MAX) })
        .await
}

async fn waiting_place(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    entry: crate::types::MergeQueueEntryId,
) -> Result<Option<i16>, crate::Error> {
    crate::schema::merge_queue_entries::table
        .filter(crate::schema::merge_queue_entries::project_id.eq(project_id))
        .filter(crate::schema::merge_queue_entries::id.eq(entry))
        .filter(crate::schema::merge_queue_entries::left_reason.is_null())
        .select(crate::schema::merge_queue_entries::place.assume_not_null())
        .load_at_most_one(connection)
        .await
}

pub async fn leave(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    entry: crate::types::MergeQueueEntryId,
    reason: crate::types::merge_queue::LeaveReason,
) -> Result<bool, crate::Error> {
    let Some(place) = waiting_place(connection, project_id, entry).await? else {
        return Ok(false);
    };
    let now = connection.now();
    diesel::update(
        crate::schema::merge_queue_entries::table
            .filter(crate::schema::merge_queue_entries::id.eq(entry)),
    )
    .set((
        crate::schema::merge_queue_entries::place.eq(None::<i16>),
        crate::schema::merge_queue_entries::left_reason.eq(Some(reason)),
        crate::schema::merge_queue_entries::left_at.eq(Some(now.get())),
    ))
    .execute_one(connection)
    .await?;
    diesel::update(
        crate::schema::merge_queue_entries::table
            .filter(crate::schema::merge_queue_entries::project_id.eq(project_id))
            .filter(crate::schema::merge_queue_entries::place.gt(place)),
    )
    .set(
        crate::schema::merge_queue_entries::place
            .eq(crate::schema::merge_queue_entries::place - 1_i16),
    )
    .execute_at_most(connection, merge_queue::LINE_ENTRIES_MAX)
    .await?;
    Ok(true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveTo {
    Front,
    Before(crate::types::MergeQueueEntryId),
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveOutcome {
    Moved,
    NotWaiting,
}

pub async fn move_waiting(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    entry: crate::types::MergeQueueEntryId,
    to: MoveTo,
) -> Result<MoveOutcome, crate::Error> {
    let Some(from) = waiting_place(connection, project_id, entry).await? else {
        return Ok(MoveOutcome::NotWaiting);
    };
    let target = match to {
        MoveTo::Front => FIRST_PLACE,
        MoveTo::Before(other) => match waiting_place(connection, project_id, other).await? {
            Some(place) if place > from => place - 1,
            Some(place) => place,
            None => return Ok(MoveOutcome::NotWaiting),
        },
    };
    if target == from {
        return Ok(MoveOutcome::Moved);
    }
    let shift = if target < from { 1_i16 } else { -1_i16 };
    let moved = diesel::dsl::case_when(
        crate::schema::merge_queue_entries::id.eq(entry),
        Some(target).into_sql::<diesel::sql_types::Nullable<diesel::sql_types::SmallInt>>(),
    )
    .otherwise(crate::schema::merge_queue_entries::place + shift);
    diesel::update(
        crate::schema::merge_queue_entries::table
            .filter(crate::schema::merge_queue_entries::project_id.eq(project_id))
            .filter(
                crate::schema::merge_queue_entries::place
                    .between(from.min(target), from.max(target)),
            ),
    )
    .set(crate::schema::merge_queue_entries::place.eq(moved))
    .execute_exact(connection, usize::from(from.abs_diff(target)) + 1)
    .await?;
    Ok(MoveOutcome::Moved)
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::merge_queue_batches)]
struct BatchRow {
    id: crate::types::MergeQueueBatchId,
    public_id: crate::types::Uuidv7,
    main_sha: crate::types::Commit,
    formed_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::merge_queue_batch_entries)]
pub struct BatchEntry {
    pub place: crate::types::PositiveSmallint,
    pub entry_id: crate::types::MergeQueueEntryId,
    #[diesel(select_expression = crate::schema::merge_queue_entries::pr_number)]
    pub pr_number: crate::types::PositiveInteger,
    #[diesel(select_expression = crate::schema::merge_queue_entries::head_sha)]
    pub head_sha: crate::types::Commit,
    pub combined_sha: Option<crate::types::Commit>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::merge_queue_batch_runs)]
pub struct BatchRun {
    pub number: crate::types::PositiveSmallint,
    pub last_place: crate::types::PositiveSmallint,
    pub run_id: crate::types::RunId,
    pub result: Option<crate::types::merge_queue::RunResult>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenBatch {
    pub id: crate::types::MergeQueueBatchId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub main_sha: crate::types::Commit,
    pub formed_at: time::OffsetDateTime,
    pub entries: Vec<BatchEntry>,
    pub runs: Vec<BatchRun>,
}

impl OpenBatch {
    fn combined_entries(&self) -> impl Iterator<Item = &BatchEntry> {
        self.entries.iter().filter(|entry| entry.combined_sha.is_some())
    }

    #[must_use]
    pub fn combined(&self) -> Option<merge_queue::Batch<crate::types::MergeQueueEntryId>> {
        merge_queue::Batch::new(self.combined_entries().map(|entry| entry.entry_id).collect())
    }

    #[must_use]
    pub fn finished_runs(&self) -> Vec<merge_queue::FinishedRun> {
        self.runs
            .iter()
            .filter_map(|run| {
                let entries = self
                    .combined_entries()
                    .take_while(|entry| entry.place <= run.last_place)
                    .count();
                run.result.map(|result| merge_queue::FinishedRun { entries, result: result.into() })
            })
            .collect()
    }

    fn entries_to_test(&self) -> Option<usize> {
        let batch = self.combined()?;
        match batch.next_step(&self.finished_runs(), merge_queue::MainHealth::Green) {
            merge_queue::NextStep::Test { entries } => Some(entries),
            merge_queue::NextStep::RerunFailedJobs => Some(batch.entries().len()),
            merge_queue::NextStep::End(_) => None,
        }
    }

    fn last_place(&self, entries: usize) -> crate::types::PositiveSmallint {
        let last = entries.checked_sub(1).and_then(|before| self.combined_entries().nth(before));
        let Some(last) = last else {
            unreachable!("{entries} entries aren't part of a batch of {}", self.entries.len());
        };
        last.place
    }
}

fn positive(number: usize) -> crate::types::PositiveSmallint {
    i16::try_from(number)
        .ok()
        .and_then(|number| crate::types::PositiveSmallint::try_from(number).ok())
        .unwrap_or_else(|| unreachable!("{number} counts the entries or runs of a batch"))
}

pub async fn form_batch(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    main_sha: crate::types::Commit,
    entries: &merge_queue::Batch<crate::types::MergeQueueEntryId>,
) -> Result<crate::types::MergeQueueBatchId, crate::Error> {
    let now = connection.now();
    let entries = entries.entries();
    let batch: crate::types::MergeQueueBatchId =
        diesel::insert_into(crate::schema::merge_queue_batches::table)
            .values((
                crate::schema::merge_queue_batches::public_id.eq(crate::types::Uuidv7::new(now)),
                crate::schema::merge_queue_batches::project_id.eq(project_id),
                crate::schema::merge_queue_batches::main_sha.eq(main_sha),
                crate::schema::merge_queue_batches::entry_count.eq(positive(entries.len())),
                crate::schema::merge_queue_batches::formed_at.eq(now),
            ))
            .returning(crate::schema::merge_queue_batches::id)
            .get_one(connection)
            .await
            .map_err(|error| {
                crate::queries::retried_on(error, &["merge_queue_batches_one_open"])
            })?;
    let rows: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(before, &entry)| {
            (
                crate::schema::merge_queue_batch_entries::batch_id.eq(batch),
                crate::schema::merge_queue_batch_entries::place.eq(positive(before + 1)),
                crate::schema::merge_queue_batch_entries::project_id.eq(project_id),
                crate::schema::merge_queue_batch_entries::entry_id.eq(entry),
            )
        })
        .collect();
    diesel::insert_into(crate::schema::merge_queue_batch_entries::table)
        .values(rows)
        .execute_exact(connection, entries.len())
        .await?;
    Ok(batch)
}

pub async fn find_open_batch(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Option<OpenBatch>, crate::Error> {
    let batch: Option<BatchRow> = crate::schema::merge_queue_batches::table
        .filter(crate::schema::merge_queue_batches::project_id.eq(project_id))
        .filter(crate::schema::merge_queue_batches::ended_at.is_null())
        .select(BatchRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(BatchRow { id, public_id, main_sha, formed_at }) = batch else {
        return Ok(None);
    };
    let entries = crate::schema::merge_queue_batch_entries::table
        .inner_join(
            crate::schema::merge_queue_entries::table.on(crate::schema::merge_queue_entries::id
                .eq(crate::schema::merge_queue_batch_entries::entry_id)),
        )
        .filter(crate::schema::merge_queue_batch_entries::batch_id.eq(id))
        .order(crate::schema::merge_queue_batch_entries::place.asc())
        .select(BatchEntry::as_select())
        .load_at_most(connection, const { rows_max(merge_queue::BATCH_ENTRIES_MAX) })
        .await?;
    let runs = crate::schema::merge_queue_batch_runs::table
        .filter(crate::schema::merge_queue_batch_runs::batch_id.eq(id))
        .order(crate::schema::merge_queue_batch_runs::number.asc())
        .select(BatchRun::as_select())
        .load_at_most(connection, const { rows_max(merge_queue::BATCH_RUNS_MAX) })
        .await?;
    Ok(Some(OpenBatch { id, public_id, project_id, main_sha, formed_at, entries, runs }))
}

pub async fn combine(
    connection: &mut crate::WriteConnection<'_>,
    batch: &OpenBatch,
    commits: &[(crate::types::MergeQueueEntryId, crate::types::Commit)],
) -> Result<(), crate::Error> {
    for &(entry, commit) in commits {
        diesel::update(
            crate::schema::merge_queue_batch_entries::table
                .filter(crate::schema::merge_queue_batch_entries::batch_id.eq(batch.id))
                .filter(crate::schema::merge_queue_batch_entries::entry_id.eq(entry)),
        )
        .set(crate::schema::merge_queue_batch_entries::combined_sha.eq(Some(commit)))
        .execute_one(connection)
        .await?;
    }
    Ok(())
}

pub async fn start_run(
    connection: &mut crate::WriteConnection<'_>,
    batch: &OpenBatch,
    run: crate::types::RunId,
) -> Result<(), crate::Error> {
    let Some(entries) = batch.entries_to_test() else {
        unreachable!("{:?} has nothing to test", batch.id);
    };
    let now = connection.now();
    diesel::insert_into(crate::schema::merge_queue_batch_runs::table)
        .values((
            crate::schema::merge_queue_batch_runs::batch_id.eq(batch.id),
            crate::schema::merge_queue_batch_runs::number.eq(positive(batch.runs.len() + 1)),
            crate::schema::merge_queue_batch_runs::project_id.eq(batch.project_id),
            crate::schema::merge_queue_batch_runs::last_place.eq(batch.last_place(entries)),
            crate::schema::merge_queue_batch_runs::run_id.eq(run),
            crate::schema::merge_queue_batch_runs::created_at.eq(now),
        ))
        .execute_one(connection)
        .await
}

pub async fn finish_run(
    connection: &mut crate::WriteConnection<'_>,
    batch: crate::types::MergeQueueBatchId,
    result: merge_queue::RunResult,
) -> Result<(), crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::merge_queue_batch_runs::table
            .filter(crate::schema::merge_queue_batch_runs::batch_id.eq(batch))
            .filter(crate::schema::merge_queue_batch_runs::result.is_null()),
    )
    .set((
        crate::schema::merge_queue_batch_runs::result
            .eq(Some(crate::types::merge_queue::RunResult::from(result))),
        crate::schema::merge_queue_batch_runs::finished_at.eq(Some(now.get())),
    ))
    .execute_one(connection)
    .await
}

pub async fn land(
    connection: &mut crate::WriteConnection<'_>,
    batch: &OpenBatch,
    entries: usize,
) -> Result<merge_queue::LineState, crate::Error> {
    let last_place = batch.last_place(entries);
    let passed = batch.runs.iter().find(|run| {
        run.last_place == last_place
            && run.result == Some(crate::types::merge_queue::RunResult::Passed)
    });
    let Some(passed) = passed else {
        unreachable!("a batch lands only at a commit whose run passed");
    };
    let now = connection.now();
    diesel::update(
        crate::schema::merge_queue_batches::table
            .filter(crate::schema::merge_queue_batches::id.eq(batch.id)),
    )
    .set((
        crate::schema::merge_queue_batches::landed_run_number.eq(Some(passed.number)),
        crate::schema::merge_queue_batches::ended_at.eq(Some(now.get())),
    ))
    .execute_one(connection)
    .await?;
    for entry in batch.combined_entries().take(entries) {
        leave(
            connection,
            batch.project_id,
            entry.entry_id,
            crate::types::merge_queue::LeaveReason::Landed,
        )
        .await?;
    }
    record_event(connection, batch.project_id, merge_queue::LineEvent::BatchLanded).await
}

pub async fn give_up(
    connection: &mut crate::WriteConnection<'_>,
    batch: &OpenBatch,
    cause: merge_queue::GiveUp,
) -> Result<merge_queue::LineState, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::merge_queue_batches::table
            .filter(crate::schema::merge_queue_batches::id.eq(batch.id)),
    )
    .set((
        crate::schema::merge_queue_batches::give_up_cause
            .eq(Some(crate::types::merge_queue::GiveUpCause::from(cause))),
        crate::schema::merge_queue_batches::ended_at.eq(Some(now.get())),
    ))
    .execute_one(connection)
    .await?;
    record_event(connection, batch.project_id, merge_queue::LineEvent::BatchGivenUp(cause)).await
}
