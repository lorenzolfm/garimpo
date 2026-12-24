use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::runs::table, crate::schema::schedules::table);
pair_not_equal!(crate::schema::slots::table, crate::schema::projects::table);
pair_not_equal!(crate::schema::slots::table, crate::schema::schedules::table);

pub const LONG_RUNNING_JOBS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(64).unwrap();
pub const DURATION_SAMPLES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(100).unwrap();
pub const DURATION_SAMPLE_DAYS: i64 = 30;
pub const PROJECTS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(256).unwrap();
pub const DEPLOY_CHECKS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(256).unwrap();
pub const DEPLOY_DAYS: i64 = 7;
pub const NETWORK_FAILURE_HOURS: i64 = 24;
pub const SCHEDULED_SLOTS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(4_096).unwrap();
pub const SCHEDULED_SLOT_DAYS: i64 = 28;

const DEFAULT_BRANCH_PREFIX: &str = "refs/heads/";

const _: () = assert!(DURATION_SAMPLE_DAYS > 0);
const _: () = assert!(DEPLOY_DAYS > 0);
const _: () = assert!(NETWORK_FAILURE_HOURS > 0);
const _: () = assert!(SCHEDULED_SLOT_DAYS > 0);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
pub struct LongRunningJob {
    #[diesel(select_expression = crate::schema::projects::slug)]
    #[diesel(select_expression_type = crate::schema::projects::slug)]
    pub project_slug: crate::types::ProjectSlug,
    #[diesel(select_expression = crate::schema::runs::project_id)]
    #[diesel(select_expression_type = crate::schema::runs::project_id)]
    pub project_id: crate::types::ProjectId,
    pub name: crate::types::JobName,
    pub required_arch: crate::types::WorkerArch,
    #[diesel(select_expression = crate::schema::jobs::started_at.assume_not_null())]
    #[diesel(select_expression_type = diesel::dsl::AssumeNotNull<crate::schema::jobs::started_at>)]
    pub started_at: time::OffsetDateTime,
}

pub async fn list_long_running_jobs(
    connection: &mut crate::ReadConnection<'_>,
    started_before: time::OffsetDateTime,
) -> Result<Vec<LongRunningJob>, crate::Error> {
    crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Running))
        .filter(crate::schema::jobs::kind.ne_all(crate::types::JobKind::BATCH))
        .filter(crate::schema::jobs::started_at.le(started_before))
        .select(LongRunningJob::as_select())
        .order((crate::schema::jobs::started_at.asc(), crate::schema::jobs::id.asc()))
        .load_up_to(connection, LONG_RUNNING_JOBS_MAX)
        .await
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_attempt_resources, check_for_backend(diesel::pg::Pg))]
struct AttemptDurationRow {
    wall_time_ms: Option<crate::types::PositiveBigint>,
}

pub async fn list_recent_durations(
    connection: &mut crate::ReadConnection<'_>,
    job: &LongRunningJob,
) -> Result<Vec<std::time::Duration>, crate::Error> {
    let since = connection.now().get() - time::Duration::days(DURATION_SAMPLE_DAYS);
    let rows: Vec<AttemptDurationRow> = crate::schema::job_attempt_resources::table
        .filter(crate::schema::job_attempt_resources::project_id.eq(job.project_id))
        .filter(crate::schema::job_attempt_resources::job_name.eq(&job.name))
        .filter(crate::schema::job_attempt_resources::required_arch.eq(job.required_arch))
        .filter(crate::schema::job_attempt_resources::outcome.eq(crate::types::JobState::Succeeded))
        .filter(crate::schema::job_attempt_resources::from_cache.eq(false))
        .filter(crate::schema::job_attempt_resources::wall_time_ms.is_not_null())
        .filter(crate::schema::job_attempt_resources::recorded_at.ge(since))
        .select(AttemptDurationRow::as_select())
        .order((
            crate::schema::job_attempt_resources::recorded_at.desc(),
            crate::schema::job_attempt_resources::job_id.desc(),
            crate::schema::job_attempt_resources::attempt.desc(),
        ))
        .load_up_to(connection, DURATION_SAMPLES_MAX)
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| row.wall_time_ms)
        .map(|millis| {
            std::time::Duration::from_millis(
                u64::try_from(*millis).unwrap_or_else(|_| unreachable!("PositiveBigint > 0")),
            )
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueLane {
    Build,
    Deploy,
}

impl QueueLane {
    pub const ALL: [Self; 2] = [Self::Build, Self::Deploy];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Deploy => "deploy",
        }
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
pub struct OldestQueuedJob {
    #[diesel(select_expression = crate::schema::projects::slug)]
    #[diesel(select_expression_type = crate::schema::projects::slug)]
    pub project_slug: crate::types::ProjectSlug,
    #[diesel(
        select_expression = crate::queries::ci_runs::job_queued_at().assume_not_null(),
        select_expression_type =
            diesel::dsl::AssumeNotNull<crate::queries::ci_runs::JobQueuedAt>,
    )]
    pub queued_at: time::OffsetDateTime,
}

pub async fn list_oldest_queued_jobs(
    connection: &mut crate::ReadConnection<'_>,
    lane: QueueLane,
) -> Result<Vec<OldestQueuedJob>, crate::Error> {
    let now = connection.now().get();
    let ready = crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
        .filter(crate::schema::jobs::kind.ne_all(crate::types::JobKind::BATCH))
        .filter(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
        .filter(crate::queries::ci_runs::job_ready(now))
        .distinct_on(crate::schema::projects::slug)
        .order((
            crate::schema::projects::slug.asc(),
            crate::queries::ci_runs::job_queued_at().asc(),
            crate::schema::jobs::id.asc(),
        ))
        .select(OldestQueuedJob::as_select());
    match lane {
        QueueLane::Build => {
            ready
                .filter(crate::queries::ci_runs::declares_no_secrets())
                .load_up_to(connection, PROJECTS_MAX)
                .await
        },
        QueueLane::Deploy => {
            ready
                .filter(crate::queries::ci_runs::run_may_receive_secrets())
                .load_up_to(connection, PROJECTS_MAX)
                .await
        },
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
pub struct FinishedDeploy {
    #[diesel(select_expression = crate::schema::projects::slug)]
    #[diesel(select_expression_type = crate::schema::projects::slug)]
    pub project_slug: crate::types::ProjectSlug,
    pub name: crate::types::JobName,
    pub state: crate::types::JobState,
    pub started_at: Option<time::OffsetDateTime>,
    pub finished_at: Option<time::OffsetDateTime>,
}

pub async fn list_latest_deploys(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<FinishedDeploy>, crate::Error> {
    let since = connection.now().get() - time::Duration::days(DEPLOY_DAYS);
    crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::runs::created_at.ge(since))
        .filter(crate::schema::runs::trigger_event.eq(crate::types::RunTriggerEvent::Push))
        .filter(crate::schema::runs::ref_name.eq(crate::queries::sql_functions::branch_ref_name(
            DEFAULT_BRANCH_PREFIX,
            crate::schema::projects::default_branch,
        )))
        .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::Step))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::JobState::Succeeded,
            crate::types::JobState::Failed,
            crate::types::JobState::TimedOut,
            crate::types::JobState::WorkerLost,
        ]))
        .filter(crate::schema::jobs::condition_skipped.is_null())
        .filter(crate::queries::ci_runs::declares_secrets())
        .distinct_on((crate::schema::projects::slug, crate::schema::jobs::name))
        .order((
            crate::schema::projects::slug.asc(),
            crate::schema::jobs::name.asc(),
            crate::schema::runs::created_at.desc(),
            crate::schema::jobs::id.desc(),
        ))
        .select(FinishedDeploy::as_select())
        .load_up_to(connection, DEPLOY_CHECKS_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
pub struct NetworkFailures {
    #[diesel(select_expression = crate::schema::projects::slug)]
    #[diesel(select_expression_type = crate::schema::projects::slug)]
    pub project_slug: crate::types::ProjectSlug,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    pub jobs: i64,
}

pub async fn count_network_failures(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<NetworkFailures>, crate::Error> {
    let since = connection.now().get() - time::Duration::hours(NETWORK_FAILURE_HOURS);
    crate::schema::projects::table
        .inner_join(
            crate::schema::runs::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .inner_join(
            crate::schema::jobs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::jobs::network_failure.is_not_null())
        .filter(crate::schema::jobs::finished_at.ge(since))
        .group_by(crate::schema::projects::slug)
        .select(NetworkFailures::as_select())
        .order(crate::schema::projects::slug.asc())
        .load_up_to(connection, PROJECTS_MAX)
        .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotResult {
    Worked,
    Failed,
    Missed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedSlot {
    pub schedule_id: crate::types::ScheduleId,
    pub project_slug: crate::types::ProjectSlug,
    pub kind: crate::types::BatchKind,
    pub result: SlotResult,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::slots, check_for_backend(diesel::pg::Pg))]
struct EndedSlotRow {
    #[diesel(select_expression = crate::schema::schedules::id)]
    #[diesel(select_expression_type = crate::schema::schedules::id)]
    schedule_id: crate::types::ScheduleId,
    #[diesel(select_expression = crate::schema::projects::slug)]
    #[diesel(select_expression_type = crate::schema::projects::slug)]
    project_slug: crate::types::ProjectSlug,
    kind: crate::types::BatchKind,
    status: crate::types::SlotStatus,
    run_id: Option<crate::types::RunId>,
    #[diesel(select_expression = crate::schema::runs::state.nullable())]
    #[diesel(select_expression_type = diesel::dsl::Nullable<crate::schema::runs::state>)]
    run_state: Option<crate::types::RunState>,
}

pub async fn list_ended_scheduled_slots(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<EndedSlot>, crate::Error> {
    let since = connection.now().get() - time::Duration::days(SCHEDULED_SLOT_DAYS);
    let rows: Vec<EndedSlotRow> = crate::schema::slots::table
        .inner_join(
            crate::schema::schedules::table
                .on(crate::schema::slots::schedule_id.eq(crate::schema::schedules::id.nullable())),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::slots::project_id.eq(crate::schema::projects::id)),
        )
        .left_join(
            crate::schema::runs::table
                .on(crate::schema::slots::run_id.eq(crate::schema::runs::id.nullable())),
        )
        .filter(crate::schema::schedules::enabled.eq(true))
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(
            crate::schema::slots::status
                .eq_any([crate::types::SlotStatus::Completed, crate::types::SlotStatus::Missed]),
        )
        .filter(crate::schema::slots::starts_at.ge(since))
        .select(EndedSlotRow::as_select())
        .order((crate::schema::slots::starts_at.desc(), crate::schema::slots::id.desc()))
        .load_up_to(connection, SCHEDULED_SLOTS_MAX)
        .await?;
    let failed_runs: Vec<crate::types::RunId> = rows
        .iter()
        .filter(|row| row.run_state == Some(crate::types::RunState::Failed))
        .filter_map(|row| row.run_id)
        .collect();
    let without_result = list_runs_without_result(connection, &failed_runs).await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let result = match (row.status, row.run_state) {
                (crate::types::SlotStatus::Missed, _) => SlotResult::Missed,
                (_, Some(crate::types::RunState::Succeeded)) => SlotResult::Worked,
                (_, Some(crate::types::RunState::Failed)) => {
                    let failed = row.run_id.is_some_and(|run| without_result.contains(&run));
                    if failed { SlotResult::Failed } else { SlotResult::Worked }
                },
                _ => return None,
            };
            Some(EndedSlot {
                schedule_id: row.schedule_id,
                project_slug: row.project_slug,
                kind: row.kind,
                result,
            })
        })
        .collect())
}

async fn list_runs_without_result(
    connection: &mut crate::ReadConnection<'_>,
    failed_runs: &[crate::types::RunId],
) -> Result<std::collections::BTreeSet<crate::types::RunId>, crate::Error> {
    if failed_runs.is_empty() {
        return Ok(std::collections::BTreeSet::new());
    }
    assert!(failed_runs.len() <= usize::from(SCHEDULED_SLOTS_MAX.get()));
    let found: Vec<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq_any(failed_runs))
        .filter(
            crate::schema::jobs::state
                .eq_any([
                    crate::types::JobState::Failed,
                    crate::types::JobState::WorkerLost,
                    crate::types::JobState::Preempted,
                ])
                .or(crate::schema::jobs::state
                    .eq(crate::types::JobState::TimedOut)
                    .and(crate::schema::jobs::kind.eq(crate::types::JobKind::Mutation))),
        )
        .select(crate::schema::jobs::run_id)
        .distinct()
        .load_at_most(connection, SCHEDULED_SLOTS_MAX.get())
        .await?;
    Ok(found.into_iter().collect())
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
pub struct WorkerStanding {
    pub name: crate::types::WorkerName,
    pub status: crate::types::WorkerStatus,
    pub last_heartbeat_at: time::OffsetDateTime,
    pub gate_kind: Option<crate::types::WorkerGateKind>,
    pub gated_since: Option<time::OffsetDateTime>,
    pub build: Option<crate::types::WorkerBuild>,
    pub build_since: Option<time::OffsetDateTime>,
}

pub async fn list_worker_standings(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<WorkerStanding>, crate::Error> {
    crate::schema::workers::table
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .select(WorkerStanding::as_select())
        .order(crate::schema::workers::id.asc())
        .load_at_most(connection, crate::queries::metrics::COUNTED_WORKERS_MAX)
        .await
}
