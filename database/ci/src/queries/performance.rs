use crate::Run as _;
use diesel::PgAnyJsonExpressionMethods as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

const WINDOW_RUNS_MAX: u16 = 5_000;
const WINDOW_JOBS_MAX: u16 = 20_000;
const WINDOW_WORKERS_MAX: u16 = 256;
pub const BATCH_WINDOW_PROJECTS_MAX: u16 = crate::queries::ci_projects::DECLARED_PROJECTS_MAX;

const WINDOW_RUNS_MAX_NZ: std::num::NonZeroU16 = match std::num::NonZeroU16::new(WINDOW_RUNS_MAX) {
    Some(value) => value,
    None => unreachable!(),
};
const WINDOW_JOBS_MAX_NZ: std::num::NonZeroU16 = match std::num::NonZeroU16::new(WINDOW_JOBS_MAX) {
    Some(value) => value,
    None => unreachable!(),
};
const BATCH_WINDOW_JOBS_MAX_NZ: std::num::NonZeroU16 = std::num::NonZeroU16::MAX;
const WINDOW_WORKERS_MAX_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(WINDOW_WORKERS_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };

const LATEST_REFS_PER_EVENT: usize = 3;
const LATEST_RUNS_MAX: u16 = 20;
const LATEST_CHECKS_MAX_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(LATEST_RUNS_MAX * crate::queries::ci_runs::RUN_JOBS_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };

const _: () = assert!(WINDOW_RUNS_MAX > 0);
const _: () = assert!(WINDOW_JOBS_MAX >= WINDOW_RUNS_MAX);
const _: () = assert!(WINDOW_WORKERS_MAX > 0);
const _: () = assert!(BATCH_WINDOW_PROJECTS_MAX > 0);
const _: () = assert!(BATCH_WINDOW_JOBS_MAX_NZ.get() >= WINDOW_JOBS_MAX);
#[expect(clippy::as_conversions, reason = "a u16 widens to a usize, as `From` isn't const")]
const _: () = assert!(
    crate::types::RunTriggerEvent::ALL.len() * (LATEST_REFS_PER_EVENT + 1)
        <= LATEST_RUNS_MAX as usize
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerformanceRun {
    pub id: crate::types::RunId,
    pub head_sha: crate::types::Commit,
    pub state: crate::types::RunState,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub asked_by_bot: bool,
    pub activity: crate::queries::ci_runs::RunActivity,
    pub created_at: time::OffsetDateTime,
    pub started_at: Option<time::OffsetDateTime>,
    pub finished_at: Option<time::OffsetDateTime>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_attempt_outcomes)]
pub struct AttemptOutcome {
    pub attempt: crate::types::NonNegativeSmallint,
    pub state: crate::types::JobState,
    pub summary_markdown: Option<crate::types::SummaryMarkdown>,
    pub finished_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerformanceJob {
    pub id: crate::types::JobId,
    pub run_id: crate::types::RunId,
    pub head_sha: crate::types::Commit,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub base_sha: Option<crate::types::Commit>,
    pub earlier_attempts: Vec<AttemptOutcome>,
    pub run_state: crate::types::RunState,
    pub name: crate::types::JobName,
    pub kind: crate::types::JobKind,
    pub output_existed: bool,
    pub depends_on: crate::types::ci::JobDependencies,
    pub state: crate::types::JobState,
    pub attempt: crate::types::NonNegativeSmallint,
    pub worker_id: Option<crate::types::WorkerId>,
    pub summary_markdown: Option<crate::types::SummaryMarkdown>,
    pub failure_cause: Option<crate::types::FailureCause>,
    pub created_at: time::OffsetDateTime,
    pub started_at: Option<time::OffsetDateTime>,
    pub finished_at: Option<time::OffsetDateTime>,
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
#[diesel(table_name = crate::schema::jobs)]
pub struct WorkerRunSlice {
    #[diesel(
        select_expression = crate::schema::jobs::worker_id.assume_not_null(),
        select_expression_type = diesel::dsl::AssumeNotNull<crate::schema::jobs::worker_id>,
    )]
    pub worker_id: crate::types::WorkerId,
    #[diesel(
        select_expression = crate::schema::jobs::started_at.assume_not_null(),
        select_expression_type = diesel::dsl::AssumeNotNull<crate::schema::jobs::started_at>,
    )]
    pub started_at: time::OffsetDateTime,
    pub finished_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerformanceWorker {
    pub id: crate::types::WorkerId,
    pub name: crate::types::WorkerName,
    pub status: crate::types::WorkerStatus,
    pub max_concurrency: crate::types::ci::MaxConcurrency,
    pub created_at: time::OffsetDateTime,
    pub revoked_at: Option<time::OffsetDateTime>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct PerformanceRunRow {
    id: crate::types::RunId,
    head_sha: crate::types::Commit,
    state: crate::types::RunState,
    trigger_event: crate::types::RunTriggerEvent,
    pr_sender_is_bot: Option<bool>,
    actor: crate::types::GithubActor,
    created_at: time::OffsetDateTime,
    started_at: Option<time::OffsetDateTime>,
    finished_at: Option<time::OffsetDateTime>,
    held_micros: crate::types::NonNegativeBigint,
    waiting_micros: crate::types::NonNegativeBigint,
    running_micros: crate::types::NonNegativeBigint,
    state_since: time::OffsetDateTime,
    released_at: Option<time::OffsetDateTime>,
}

type SpecText = diesel::dsl::Nullable<
    diesel::dsl::RetrieveAsText<crate::schema::jobs::spec_json, &'static str>,
>;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct PerformanceJobRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
    #[diesel(select_expression = crate::schema::runs::project_id)]
    #[diesel(select_expression_type = crate::schema::runs::project_id)]
    project_id: crate::types::ProjectId,
    #[diesel(select_expression = crate::schema::runs::head_sha)]
    #[diesel(select_expression_type = crate::schema::runs::head_sha)]
    head_sha: crate::types::Commit,
    #[diesel(select_expression = crate::schema::runs::trigger_event)]
    #[diesel(select_expression_type = crate::schema::runs::trigger_event)]
    trigger_event: crate::types::RunTriggerEvent,
    #[diesel(select_expression = crate::schema::runs::base_sha)]
    #[diesel(select_expression_type = crate::schema::runs::base_sha)]
    base_sha: Option<crate::types::Commit>,
    #[diesel(select_expression = crate::schema::runs::state)]
    #[diesel(select_expression_type = crate::schema::runs::state)]
    run_state: crate::types::RunState,
    name: crate::types::JobName,
    kind: crate::types::JobKind,
    #[diesel(
        select_expression = crate::schema::jobs::spec_json
            .retrieve_as_text("cache_status")
            .nullable(),
        select_expression_type = SpecText,
    )]
    cache_status: Option<String>,
    #[diesel(
        select_expression = crate::schema::jobs::spec_json
            .retrieve_as_text("rebuild")
            .nullable(),
        select_expression_type = SpecText,
    )]
    rebuild: Option<String>,
    depends_on: crate::types::ci::JobDependencies,
    state: crate::types::JobState,
    attempt: crate::types::NonNegativeSmallint,
    worker_id: Option<crate::types::WorkerId>,
    summary_markdown: Option<crate::types::SummaryMarkdown>,
    failure_cause: Option<crate::types::FailureCause>,
    created_at: time::OffsetDateTime,
    started_at: Option<time::OffsetDateTime>,
    finished_at: Option<time::OffsetDateTime>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_attempt_outcomes)]
struct AttemptOutcomeRow {
    job_id: crate::types::JobId,
    #[diesel(embed)]
    outcome: AttemptOutcome,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct WorkerRunSliceRow {
    id: crate::types::JobId,
    #[diesel(embed)]
    slice: WorkerRunSlice,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct PerformanceWorkerRow {
    id: crate::types::WorkerId,
    name: crate::types::WorkerName,
    status: crate::types::WorkerStatus,
    max_concurrency: crate::types::ci::MaxConcurrency,
    created_at: time::OffsetDateTime,
    revoked_at: Option<time::OffsetDateTime>,
}

pub async fn list_project_runs_in_window(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> Result<Vec<PerformanceRun>, crate::Error> {
    assert!(to >= from);
    let rows: Vec<PerformanceRunRow> = crate::schema::runs::table
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::runs::created_at.ge(from))
                .and(crate::schema::runs::created_at.le(to)),
        )
        .order((crate::schema::runs::created_at.desc(), crate::schema::runs::id.desc()))
        .select(PerformanceRunRow::as_select())
        .load_up_to(connection, WINDOW_RUNS_MAX_NZ)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| PerformanceRun {
            id: row.id,
            head_sha: row.head_sha,
            state: row.state,
            trigger_event: row.trigger_event,
            asked_by_bot: row.released_at.is_none()
                && (row.pr_sender_is_bot == Some(true) || row.actor.as_str().ends_with("[bot]")),
            activity: crate::queries::ci_runs::RunActivity::from_columns(
                row.held_micros,
                row.waiting_micros,
                row.running_micros,
                row.state_since,
                row.released_at,
            ),
            created_at: row.created_at,
            started_at: row.started_at,
            finished_at: row.finished_at,
        })
        .collect())
}

pub async fn list_project_jobs_in_window(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> Result<Vec<PerformanceJob>, crate::Error> {
    assert!(to >= from);
    let rows: Vec<PerformanceJobRow> = crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::runs::created_at.ge(from))
                .and(crate::schema::runs::created_at.le(to)),
        )
        .order((crate::schema::jobs::created_at.desc(), crate::schema::jobs::id.desc()))
        .select(PerformanceJobRow::as_select())
        .load_up_to(connection, WINDOW_JOBS_MAX_NZ)
        .await?;
    let attempts: Vec<AttemptOutcomeRow> = crate::schema::job_attempt_outcomes::table
        .inner_join(crate::schema::jobs::table.inner_join(crate::schema::runs::table))
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::runs::created_at.ge(from))
                .and(crate::schema::runs::created_at.le(to)),
        )
        .order((
            crate::schema::job_attempt_outcomes::finished_at.desc(),
            crate::schema::job_attempt_outcomes::job_id.desc(),
            crate::schema::job_attempt_outcomes::attempt.desc(),
        ))
        .select(AttemptOutcomeRow::as_select())
        .load_up_to(connection, WINDOW_JOBS_MAX_NZ)
        .await?;
    let mut earlier_attempts = group_earlier_attempts(attempts);
    Ok(rows
        .into_iter()
        .map(|row| {
            assert_eq!(row.project_id, project_id);
            let job_attempts = earlier_attempts.remove(&row.id).unwrap_or_default();
            into_performance_job(row, job_attempts)
        })
        .collect())
}

pub async fn list_projects_jobs_in_window(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
    kinds: crate::types::JobKinds,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> Result<std::collections::BTreeMap<crate::types::ProjectId, Vec<PerformanceJob>>, crate::Error>
{
    assert!(to >= from);
    assert!(project_ids.len() <= usize::from(BATCH_WINDOW_PROJECTS_MAX));
    if project_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let kind_slice = kinds.as_slice();
    let rows: Vec<PerformanceJobRow> = crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(
            crate::schema::runs::project_id
                .eq_any(project_ids)
                .and(crate::schema::jobs::kind.eq_any(kind_slice))
                .and(crate::schema::runs::created_at.ge(from))
                .and(crate::schema::runs::created_at.le(to)),
        )
        .order((crate::schema::jobs::created_at.desc(), crate::schema::jobs::id.desc()))
        .select(PerformanceJobRow::as_select())
        .load_up_to(connection, BATCH_WINDOW_JOBS_MAX_NZ)
        .await?;
    if rows.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let attempts: Vec<AttemptOutcomeRow> = crate::schema::job_attempt_outcomes::table
        .inner_join(crate::schema::jobs::table.inner_join(crate::schema::runs::table))
        .filter(
            crate::schema::runs::project_id
                .eq_any(project_ids)
                .and(crate::schema::jobs::kind.eq_any(kind_slice))
                .and(crate::schema::runs::created_at.ge(from))
                .and(crate::schema::runs::created_at.le(to)),
        )
        .order((
            crate::schema::job_attempt_outcomes::finished_at.desc(),
            crate::schema::job_attempt_outcomes::job_id.desc(),
            crate::schema::job_attempt_outcomes::attempt.desc(),
        ))
        .select(AttemptOutcomeRow::as_select())
        .load_up_to(connection, BATCH_WINDOW_JOBS_MAX_NZ)
        .await?;
    let mut earlier_attempts = group_earlier_attempts(attempts);
    let mut by_project: std::collections::BTreeMap<crate::types::ProjectId, Vec<PerformanceJob>> =
        std::collections::BTreeMap::new();
    for row in rows {
        assert!(kinds.contains(row.kind));
        let project_id = row.project_id;
        let job_attempts = earlier_attempts.remove(&row.id).unwrap_or_default();
        by_project.entry(project_id).or_default().push(into_performance_job(row, job_attempts));
    }
    assert!(by_project.len() <= project_ids.len());
    assert!(by_project.keys().all(|project_id| project_ids.contains(project_id)));
    Ok(by_project)
}

fn group_earlier_attempts(
    attempts: Vec<AttemptOutcomeRow>,
) -> std::collections::BTreeMap<crate::types::JobId, Vec<AttemptOutcome>> {
    let mut earlier_attempts: std::collections::BTreeMap<crate::types::JobId, Vec<AttemptOutcome>> =
        std::collections::BTreeMap::new();
    for attempt in attempts.into_iter().rev() {
        earlier_attempts.entry(attempt.job_id).or_default().push(attempt.outcome);
    }
    earlier_attempts
}

fn into_performance_job(
    row: PerformanceJobRow,
    earlier_attempts: Vec<AttemptOutcome>,
) -> PerformanceJob {
    assert!(
        earlier_attempts.windows(2).all(|pair| pair[0].finished_at <= pair[1].finished_at),
        "earlier attempts must be ordered by finished_at ascending",
    );
    PerformanceJob {
        id: row.id,
        run_id: row.run_id,
        head_sha: row.head_sha,
        trigger_event: row.trigger_event,
        base_sha: row.base_sha,
        earlier_attempts,
        run_state: row.run_state,
        name: row.name,
        kind: row.kind,
        output_existed: row.rebuild.as_deref() != Some("true")
            && matches!(row.cache_status.as_deref(), Some("local" | "cached")),
        depends_on: row.depends_on,
        state: row.state,
        attempt: row.attempt,
        worker_id: row.worker_id,
        summary_markdown: row.summary_markdown,
        failure_cause: row.failure_cause,
        created_at: row.created_at,
        started_at: row.started_at,
        finished_at: row.finished_at,
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct CompleteRunRow {
    id: crate::types::RunId,
    trigger_event: crate::types::RunTriggerEvent,
    ref_name: crate::types::GitRefName,
    created_at: time::OffsetDateTime,
}

pub async fn list_current_checks(
    connection: &mut crate::ReadConnection<'_>,
    project: &crate::queries::ci_projects::Project,
    from: time::OffsetDateTime,
) -> Result<Option<std::collections::BTreeSet<crate::types::JobName>>, crate::Error> {
    let evaluated = diesel::dsl::exists(
        crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq(crate::schema::runs::id))
            .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::NixEval))
            .filter(crate::schema::jobs::state.eq(crate::types::JobState::Succeeded)),
    );
    let mut latest: Vec<CompleteRunRow> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project.id))
        .filter(crate::schema::runs::created_at.ge(from))
        .filter(
            crate::schema::runs::state
                .eq_any([crate::types::RunState::Succeeded, crate::types::RunState::Failed]),
        )
        .filter(evaluated)
        .distinct_on((crate::schema::runs::trigger_event, crate::schema::runs::ref_name))
        .order((
            crate::schema::runs::trigger_event.asc(),
            crate::schema::runs::ref_name.asc(),
            crate::schema::runs::created_at.desc(),
            crate::schema::runs::id.desc(),
        ))
        .select(CompleteRunRow::as_select())
        .load_up_to(connection, WINDOW_RUNS_MAX_NZ)
        .await?;
    if latest.is_empty() {
        return Ok(None);
    }
    latest.sort_by_key(|run| std::cmp::Reverse((run.created_at, run.id)));
    let default_ref = format!("refs/heads/{}", &*project.default_branch);
    let mut refs_by_event: std::collections::BTreeMap<crate::types::RunTriggerEvent, usize> =
        std::collections::BTreeMap::new();
    let mut run_ids = Vec::new();
    for run in latest {
        let refs = refs_by_event.entry(run.trigger_event).or_default();
        if run.ref_name.as_str() == default_ref {
            run_ids.push(run.id);
        } else if *refs < LATEST_REFS_PER_EVENT {
            *refs += 1;
            run_ids.push(run.id);
        }
    }
    assert!(run_ids.len() <= usize::from(LATEST_RUNS_MAX));
    let names: Vec<crate::types::JobName> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq_any(&run_ids))
        .select(crate::schema::jobs::name)
        .distinct()
        .load_up_to(connection, LATEST_CHECKS_MAX_NZ)
        .await?;
    Ok(Some(names.into_iter().collect()))
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
pub struct SlotOccupant {
    #[diesel(select_expression = crate::schema::projects::slug)]
    #[diesel(select_expression_type = crate::schema::projects::slug)]
    pub project: crate::types::ProjectSlug,
    pub run_id: crate::types::RunId,
    pub name: crate::types::JobName,
    #[diesel(embed)]
    pub slice: WorkerRunSlice,
}

diesel::define_sql_function! {
    #[sql_name = "least"]
    fn clipped_finish(
        finished: diesel::sql_types::Nullable<diesel::sql_types::Timestamptz>,
        end: diesel::sql_types::Timestamptz,
    ) -> diesel::sql_types::Timestamptz;
}

diesel::infix_operator!(Elapsed, " - ", diesel::sql_types::Interval, backend: diesel::pg::Pg);

pub async fn list_slot_occupants(
    connection: &mut crate::ReadConnection<'_>,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> Result<Vec<SlotOccupant>, crate::Error> {
    assert!(to > from);
    let overlap = Elapsed::new(
        clipped_finish(crate::schema::jobs::finished_at, to),
        database_schema::sql_functions::greatest_timestamptz(
            crate::schema::jobs::started_at.assume_not_null(),
            from,
        ),
    );
    crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::jobs::worker_id.is_not_null())
        .filter(crate::schema::jobs::started_at.lt(to))
        .filter(
            crate::schema::jobs::finished_at
                .is_null()
                .or(crate::schema::jobs::finished_at.gt(from)),
        )
        .order((
            overlap.desc(),
            crate::schema::jobs::started_at.asc(),
            crate::schema::jobs::run_id.asc(),
            crate::schema::jobs::id.asc(),
        ))
        .select(SlotOccupant::as_select())
        .load_up_to(connection, std::num::NonZeroU16::new(3).unwrap_or_else(|| unreachable!()))
        .await
}

pub async fn list_worker_jobs_in_window(
    connection: &mut crate::ReadConnection<'_>,
    worker_ids: &[crate::types::WorkerId],
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> Result<Vec<WorkerRunSlice>, crate::Error> {
    assert!(to >= from);
    if worker_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(worker_ids.len() <= usize::from(WINDOW_WORKERS_MAX));
    let started_jobs = || {
        crate::schema::jobs::table
            .filter(crate::schema::jobs::worker_id.is_not_null())
            .filter(crate::schema::jobs::worker_id.eq_any(worker_ids))
            .filter(crate::schema::jobs::started_at.is_not_null())
            .filter(crate::schema::jobs::started_at.le(to))
            .order((crate::schema::jobs::started_at.desc(), crate::schema::jobs::id.desc()))
            .select(WorkerRunSliceRow::as_select())
    };
    let active_rows: Vec<WorkerRunSliceRow> = started_jobs()
        .filter(crate::schema::jobs::finished_at.is_null())
        .load_up_to(connection, WINDOW_JOBS_MAX_NZ)
        .await?;
    let completed_rows: Vec<WorkerRunSliceRow> = started_jobs()
        .filter(crate::schema::jobs::finished_at.ge(from))
        .load_up_to(connection, WINDOW_JOBS_MAX_NZ)
        .await?;
    let limit = usize::from(WINDOW_JOBS_MAX);
    let mut slices = Vec::with_capacity(limit.min(active_rows.len() + completed_rows.len()));
    let mut active = active_rows.into_iter().peekable();
    let mut completed = completed_rows.into_iter().peekable();
    let newest_first = std::iter::from_fn(|| match (active.peek(), completed.peek()) {
        (Some(a), Some(c)) if (a.slice.started_at, a.id) > (c.slice.started_at, c.id) => {
            active.next()
        },
        (_, Some(_)) => completed.next(),
        _ => active.next(),
    });
    slices.extend(newest_first.take(limit).map(|row| row.slice));
    Ok(slices)
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
pub struct OnlineCapacity {
    pub name: crate::types::WorkerName,
    pub max_concurrency: crate::types::ci::MaxConcurrency,
    pub blocked_ci_slots: Option<crate::types::PositiveSmallint>,
}

pub async fn list_online_capacity(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<OnlineCapacity>, crate::Error> {
    crate::schema::workers::table
        .filter(crate::schema::workers::status.eq(crate::types::WorkerStatus::Online))
        .order((crate::schema::workers::name.asc(), crate::schema::workers::id.asc()))
        .select(OnlineCapacity::as_select())
        .load_at_most(connection, WINDOW_WORKERS_MAX)
        .await
}

pub async fn list_workers_for_performance(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<PerformanceWorker>, crate::Error> {
    let rows: Vec<PerformanceWorkerRow> = crate::schema::workers::table
        .order((crate::schema::workers::name.asc(), crate::schema::workers::id.asc()))
        .select(PerformanceWorkerRow::as_select())
        .load_up_to(connection, WINDOW_WORKERS_MAX_NZ)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| PerformanceWorker {
            id: row.id,
            name: row.name,
            status: row.status,
            max_concurrency: row.max_concurrency,
            created_at: row.created_at,
            revoked_at: row.revoked_at,
        })
        .collect())
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct CompletedProjectRunCountRow {
    project_id: crate::types::ProjectId,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    count: i64,
}

pub async fn count_completed_project_runs_in_window(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> Result<u64, crate::Error> {
    assert!(to >= from);
    let completed = [crate::types::RunState::Succeeded, crate::types::RunState::Failed];
    let count: i64 = crate::schema::runs::table
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::runs::created_at.ge(from))
                .and(crate::schema::runs::created_at.le(to))
                .and(crate::schema::runs::state.eq_any(completed)),
        )
        .count()
        .load_one(connection)
        .await?;
    Ok(u64::try_from(count).unwrap_or_else(|_| unreachable!("SQL count is non-negative")))
}

pub async fn count_completed_projects_runs_in_window(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
    from: time::OffsetDateTime,
    to: time::OffsetDateTime,
) -> Result<std::collections::BTreeMap<crate::types::ProjectId, u64>, crate::Error> {
    assert!(to >= from);
    assert!(project_ids.len() <= usize::from(BATCH_WINDOW_PROJECTS_MAX));
    if project_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let limit = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by BATCH_WINDOW_PROJECTS_MAX"));
    let completed = [crate::types::RunState::Succeeded, crate::types::RunState::Failed];
    let rows: Vec<CompletedProjectRunCountRow> = crate::schema::runs::table
        .filter(
            crate::schema::runs::project_id
                .eq_any(project_ids)
                .and(crate::schema::runs::created_at.ge(from))
                .and(crate::schema::runs::created_at.le(to))
                .and(crate::schema::runs::state.eq_any(completed)),
        )
        .group_by(crate::schema::runs::project_id)
        .select(CompletedProjectRunCountRow::as_select())
        .load_at_most(connection, limit)
        .await?;
    let mut by_project = std::collections::BTreeMap::new();
    for row in rows {
        let runs =
            u64::try_from(row.count).unwrap_or_else(|_| unreachable!("SQL count is non-negative"));
        assert!(runs >= 1, "GROUP BY count(*) is positive: {runs}");
        assert!(by_project.insert(row.project_id, runs).is_none(), "grouped by project_id");
    }
    assert!(by_project.len() <= project_ids.len());
    assert!(by_project.keys().all(|project_id| project_ids.contains(project_id)));
    Ok(by_project)
}

#[cfg(feature = "testing")]
#[derive(Debug, Clone)]
pub struct SeedCompletedRun {
    pub project_id: crate::types::ProjectId,
    pub worker_id: crate::types::WorkerId,
    pub head_sha: crate::types::Commit,
    pub check_name: crate::types::JobName,
    pub job_state: crate::types::JobState,
    pub exit_code: Option<i32>,
    pub summary_markdown: Option<crate::types::SummaryMarkdown>,
    pub created_at: time::OffsetDateTime,
    pub started_at: time::OffsetDateTime,
    pub finished_at: time::OffsetDateTime,
}

#[cfg(feature = "testing")]
#[derive(Debug, Clone)]
pub enum SeedTrigger {
    Push { base_sha: Option<crate::types::Commit> },
    PullRequest { base_sha: crate::types::Commit },
}

#[cfg(feature = "testing")]
pub async fn seed_completed_run(
    connection: &mut crate::WriteConnection<'_>,
    input: &SeedCompletedRun,
) -> Result<(crate::types::RunId, crate::types::JobId), crate::Error> {
    seed_triggered_run(connection, input, &SeedTrigger::Push { base_sha: None }).await
}

#[cfg(feature = "testing")]
pub async fn seed_triggered_run(
    connection: &mut crate::WriteConnection<'_>,
    input: &SeedCompletedRun,
    trigger: &SeedTrigger,
) -> Result<(crate::types::RunId, crate::types::JobId), crate::Error> {
    let (trigger_event, base_sha, pr_number, ref_name) = match trigger {
        SeedTrigger::Push { base_sha } => {
            (crate::types::RunTriggerEvent::Push, base_sha.as_ref(), None, "refs/heads/main")
        },
        SeedTrigger::PullRequest { base_sha } => (
            crate::types::RunTriggerEvent::PullRequest,
            Some(base_sha),
            Some(crate::types::PositiveInteger::try_from(1).unwrap_or_else(|_| unreachable!())),
            "refs/pull/1/head",
        ),
    };
    assert!(input.started_at >= input.created_at);
    assert!(input.finished_at >= input.started_at);
    let now = connection.now();
    let one_big = crate::types::PositiveBigint::try_from(1).unwrap_or_else(|_| unreachable!());
    let one_attempt =
        crate::types::NonNegativeSmallint::try_from(1).unwrap_or_else(|_| unreachable!());
    let one_max = crate::types::PositiveSmallint::try_from(3).unwrap_or_else(|_| unreachable!());
    let one_lease = crate::types::NonNegativeBigint::try_from(1).unwrap_or_else(|_| unreachable!());
    let run_state = if input.job_state == crate::types::JobState::Succeeded {
        crate::types::RunState::Succeeded
    } else {
        crate::types::RunState::Failed
    };
    let ref_name = crate::types::GitRefName::try_from(ref_name).unwrap_or_else(|_| unreachable!());
    let actor =
        crate::types::GithubActor::try_from("lorenzolfm").unwrap_or_else(|_| unreachable!());
    let run_public_id = crate::types::Uuidv7::new(now);
    let zero_annotations =
        crate::types::NonNegativeBigint::try_from(0_i64).unwrap_or_else(|_| unreachable!());
    let run_id: crate::types::RunId = diesel::insert_into(crate::schema::runs::table)
        .values((
            crate::schema::runs::public_id.eq(run_public_id),
            crate::schema::runs::project_id.eq(input.project_id),
            crate::schema::runs::trigger_event.eq(trigger_event),
            crate::schema::runs::ref_name.eq(&ref_name),
            crate::schema::runs::head_sha.eq(&input.head_sha),
            crate::schema::runs::base_sha.eq(base_sha),
            crate::schema::runs::pr_number.eq(pr_number),
            crate::schema::runs::actor.eq(&actor),
            crate::schema::runs::state.eq(run_state),
            crate::schema::runs::cancel_reason.eq(None::<crate::types::RunCancelReason>),
            crate::schema::runs::version.eq(one_big),
            crate::schema::runs::annotations_version.eq(zero_annotations),
            crate::schema::runs::created_at.eq(input.created_at),
            crate::schema::runs::started_at.eq(Some(input.started_at)),
            crate::schema::runs::finished_at.eq(Some(input.finished_at)),
            crate::schema::runs::updated_at.eq(input.finished_at),
        ))
        .returning(crate::schema::runs::id)
        .get_one(connection)
        .await?;
    let job_public_id = crate::types::Uuidv7::new(now);
    let empty_deps = crate::types::ci::JobDependencies::empty();
    let empty_labels = crate::types::ci::Labels::empty();
    let empty_obj = serde_json::json!({});
    let job_id: crate::types::JobId = diesel::insert_into(crate::schema::jobs::table)
        .values((
            crate::schema::jobs::public_id.eq(job_public_id),
            crate::schema::jobs::run_id.eq(run_id),
            crate::schema::jobs::target_id.eq(None::<crate::types::TargetId>),
            crate::schema::jobs::name.eq(&input.check_name),
            crate::schema::jobs::kind.eq(crate::types::JobKind::Step),
            crate::schema::jobs::depends_on.eq(&empty_deps),
            crate::schema::jobs::required_arch.eq(crate::types::WorkerArch::X86_64),
            crate::schema::jobs::required_labels.eq(&empty_labels),
            crate::schema::jobs::spec_json.eq(&empty_obj),
            crate::schema::jobs::state.eq(input.job_state),
            crate::schema::jobs::attempt.eq(one_attempt),
            crate::schema::jobs::max_attempts.eq(one_max),
            crate::schema::jobs::worker_id.eq(Some(input.worker_id)),
            crate::schema::jobs::lease_id.eq(one_lease),
            crate::schema::jobs::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::github_check_run_id.eq(None::<crate::types::PositiveBigint>),
            crate::schema::jobs::summary_markdown.eq(&input.summary_markdown),
            crate::schema::jobs::summary_json.eq(&empty_obj),
            crate::schema::jobs::exit_code.eq(input.exit_code),
            crate::schema::jobs::created_at.eq(input.created_at),
            crate::schema::jobs::started_at.eq(Some(input.started_at)),
            crate::schema::jobs::stopping_at.eq(None::<time::OffsetDateTime>),
            crate::schema::jobs::finished_at.eq(Some(input.finished_at)),
            crate::schema::jobs::updated_at.eq(input.finished_at),
        ))
        .returning(crate::schema::jobs::id)
        .get_one(connection)
        .await?;
    Ok((run_id, job_id))
}
