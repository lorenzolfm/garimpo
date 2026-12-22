use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

diesel::allow_columns_to_appear_in_same_group_by_clause!(
    crate::schema::projects::slug,
    crate::schema::jobs::name,
    crate::schema::jobs::state,
);
diesel::allow_columns_to_appear_in_same_group_by_clause!(
    crate::schema::projects::slug,
    crate::schema::runs::state,
);

pub const COUNTED_JOB_GROUPS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(1024).unwrap();
pub const COUNTED_RUN_GROUPS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(1024).unwrap();
pub const OVERDUE_AFTER_MIN: std::time::Duration = std::time::Duration::from_secs(1);
pub const OVERDUE_AFTER_MAX: std::time::Duration = std::time::Duration::from_hours(24);
const WORKER_STATUS_COUNT_MAX: u16 = 5;
pub const COUNTED_WORKERS_MAX: u16 = 256;
const LOOKUP_IDS_MAX: u16 = 512;

const _: () = assert!(!OVERDUE_AFTER_MIN.is_zero());
const _: () = assert!(OVERDUE_AFTER_MIN.as_nanos() <= OVERDUE_AFTER_MAX.as_nanos());
const _: () = assert!(OVERDUE_AFTER_MIN.subsec_nanos() % 1_000 == 0);
const _: () = assert!(OVERDUE_AFTER_MAX.subsec_nanos() % 1_000 == 0);

#[expect(
    clippy::as_conversions,
    reason = "widening u16 in const assert against slice len where From is not const"
)]
const _: () = assert!((WORKER_STATUS_COUNT_MAX as usize) == crate::types::WorkerStatus::ALL.len());
const _: () = assert!(LOOKUP_IDS_MAX >= crate::queries::ci_runs::RUN_JOBS_MAX);
const _: () = assert!(LOOKUP_IDS_MAX >= crate::queries::runs::JOBS_PER_RUN_MAX);
const _: () = assert!(LOOKUP_IDS_MAX >= crate::queries::runs::BATCH_TICK_LIMIT);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobStateCount {
    pub project_slug: crate::types::ProjectSlug,
    pub job_name: crate::types::JobName,
    pub state: crate::types::JobState,
    pub jobs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobCounts {
    pub groups: Vec<JobStateCount>,
    pub more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerStatusCount {
    pub status: crate::types::WorkerStatus,
    pub workers: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerBlockedCiSlots {
    pub worker_name: crate::types::WorkerName,
    pub blocked_ci_slots: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerHeadroomMetric {
    pub worker_name: crate::types::WorkerName,
    pub live: crate::queries::ci_workers::LiveWorkerHeadroom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverdueAfter(std::time::Duration);

impl OverdueAfter {
    #[must_use]
    pub const fn new(duration: std::time::Duration) -> Self {
        assert!(
            duration.as_nanos() >= OVERDUE_AFTER_MIN.as_nanos(),
            "overdue_after must be at least 1s",
        );
        assert!(
            duration.as_nanos() <= OVERDUE_AFTER_MAX.as_nanos(),
            "overdue_after must be at most 24h",
        );
        assert!(
            duration.subsec_nanos() % 1_000 == 0,
            "overdue_after must have microsecond precision"
        );
        Self(duration)
    }

    #[must_use]
    pub const fn get(self) -> std::time::Duration {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverdueJobLeases {
    None,
    Some { count: std::num::NonZeroU64, oldest_overdue_seconds: u64 },
}

impl OverdueJobLeases {
    #[must_use]
    pub const fn count(self) -> u64 {
        match self {
            Self::None => 0,
            Self::Some { count, .. } => count.get(),
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct ProjectSlugRow {
    slug: crate::types::ProjectSlug,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct JobStateCountRow {
    #[diesel(select_expression = crate::schema::projects::slug)]
    #[diesel(select_expression_type = crate::schema::projects::slug)]
    project_slug: crate::types::ProjectSlug,
    name: crate::types::JobName,
    state: crate::types::JobState,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    jobs: i64,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
struct WorkerStatusCountRow {
    status: crate::types::WorkerStatus,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    workers: i64,
}

type MinLeaseExpiresAt = diesel::helper_types::min<crate::schema::jobs::lease_expires_at>;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct OverdueJobLeasesRow {
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    jobs: i64,
    #[diesel(select_expression = diesel::dsl::min(crate::schema::jobs::lease_expires_at))]
    #[diesel(select_expression_type = MinLeaseExpiresAt)]
    oldest_lease_expires_at: Option<time::OffsetDateTime>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
struct WorkerIdNameRow {
    id: crate::types::WorkerId,
    name: crate::types::WorkerName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
struct WorkerBlockedCiSlotsRow {
    name: crate::types::WorkerName,
    status: crate::types::WorkerStatus,
    max_concurrency: crate::types::ci::MaxConcurrency,
    blocked_ci_slots: Option<crate::types::PositiveSmallint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers, check_for_backend(diesel::pg::Pg))]
struct WorkerHeadroomMetricRow {
    id: crate::types::WorkerId,
    name: crate::types::WorkerName,
    status: crate::types::WorkerStatus,
    headroom_cores_free_millicores: Option<crate::types::NonNegativeInteger>,
    headroom_memory_available_mib: Option<crate::types::NonNegativeInteger>,
    headroom_root_disk_free_mib: Option<crate::types::NonNegativeBigint>,
    headroom_nix_store_disk_free_mib: Option<crate::types::NonNegativeBigint>,
    headroom_owner_active: Option<bool>,
    headroom_reported_at: Option<time::OffsetDateTime>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct RunProjectSlugRow {
    id: crate::types::RunId,
    #[diesel(embed)]
    project: ProjectSlugRow,
}

pub async fn count_jobs_by_state(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<JobCounts, crate::Error> {
    let page: crate::Page<JobStateCountRow> = crate::schema::jobs::table
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::runs::state.ne(crate::types::RunState::Held))
        .group_by((
            crate::schema::projects::slug,
            crate::schema::jobs::name,
            crate::schema::jobs::state,
        ))
        .select(JobStateCountRow::as_select())
        .order((
            diesel::dsl::count_star().desc(),
            crate::schema::projects::slug.asc(),
            crate::schema::jobs::name.asc(),
            crate::schema::jobs::state.asc(),
        ))
        .load_page(connection, COUNTED_JOB_GROUPS_MAX)
        .await?;
    let more = page.more_after().is_some();
    let groups: Vec<JobStateCount> = page
        .into_rows()
        .into_iter()
        .map(|row| {
            let jobs = u64::try_from(row.jobs).unwrap_or_else(|_| unreachable!("{}", row.jobs));
            assert!(jobs > 0, "GROUP BY count_star is always positive");
            JobStateCount {
                project_slug: row.project_slug,
                job_name: row.name,
                state: row.state,
                jobs,
            }
        })
        .collect();
    assert!(groups.len() <= usize::from(COUNTED_JOB_GROUPS_MAX.get()));
    if more {
        assert_eq!(groups.len(), usize::from(COUNTED_JOB_GROUPS_MAX.get()));
    }
    Ok(JobCounts { groups, more })
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
pub struct RunStateCount {
    #[diesel(select_expression = crate::schema::projects::slug)]
    #[diesel(select_expression_type = crate::schema::projects::slug)]
    pub project_slug: crate::types::ProjectSlug,
    pub state: crate::types::RunState,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    pub runs: i64,
}

pub async fn count_unfinished_runs(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<RunStateCount>, crate::Error> {
    crate::schema::runs::table
        .inner_join(crate::schema::projects::table)
        .filter(crate::schema::runs::state.eq_any(crate::types::RunState::UNFINISHED))
        .group_by((crate::schema::projects::slug, crate::schema::runs::state))
        .select(RunStateCount::as_select())
        .order((crate::schema::projects::slug.asc(), crate::schema::runs::state.asc()))
        .load_up_to(connection, COUNTED_RUN_GROUPS_MAX)
        .await
}

pub async fn count_workers_by_status(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<WorkerStatusCount>, crate::Error> {
    let rows: Vec<WorkerStatusCountRow> = crate::schema::workers::table
        .group_by(crate::schema::workers::status)
        .select(WorkerStatusCountRow::as_select())
        .order(crate::schema::workers::status.asc())
        .load_at_most(connection, WORKER_STATUS_COUNT_MAX)
        .await?;
    assert!(rows.len() <= crate::types::WorkerStatus::ALL.len());
    Ok(rows
        .into_iter()
        .map(|row| {
            let workers =
                u64::try_from(row.workers).unwrap_or_else(|_| unreachable!("{}", row.workers));
            assert!(workers > 0, "GROUP BY count_star is always positive");
            WorkerStatusCount { status: row.status, workers }
        })
        .collect())
}

pub async fn list_worker_blocked_ci_slots(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<WorkerBlockedCiSlots>, crate::Error> {
    let rows: Vec<WorkerBlockedCiSlotsRow> = crate::schema::workers::table
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .select(WorkerBlockedCiSlotsRow::as_select())
        .order(crate::schema::workers::id.asc())
        .load_at_most(connection, COUNTED_WORKERS_MAX)
        .await?;
    assert!(rows.len() <= usize::from(COUNTED_WORKERS_MAX));
    Ok(rows
        .into_iter()
        .map(|row| {
            let max_blocked = u64::try_from(row.max_concurrency.get())
                .unwrap_or_else(|_| unreachable!("MaxConcurrency is positive"))
                .saturating_sub(1);
            let blocked_ci_slots = match row.status {
                crate::types::WorkerStatus::Online | crate::types::WorkerStatus::Draining => row
                    .blocked_ci_slots
                    .map_or(0, |value| {
                        u64::try_from(*value)
                            .unwrap_or_else(|_| unreachable!("PositiveSmallint is positive"))
                    })
                    .min(max_blocked),
                crate::types::WorkerStatus::Gated
                | crate::types::WorkerStatus::Offline
                | crate::types::WorkerStatus::Revoked => 0,
            };
            WorkerBlockedCiSlots { worker_name: row.name, blocked_ci_slots }
        })
        .collect())
}

pub async fn list_worker_headroom(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<WorkerHeadroomMetric>, crate::Error> {
    let now = connection.now().get();
    let rows: Vec<WorkerHeadroomMetricRow> = crate::schema::workers::table
        .filter(crate::schema::workers::status.ne(crate::types::WorkerStatus::Revoked))
        .select(WorkerHeadroomMetricRow::as_select())
        .order(crate::schema::workers::id.asc())
        .load_at_most(connection, COUNTED_WORKERS_MAX)
        .await?;
    assert!(rows.len() <= usize::from(COUNTED_WORKERS_MAX));
    let mut results = Vec::with_capacity(rows.len());
    for row in rows {
        let stored = crate::queries::ci_workers::StoredWorkerHeadroom::from_columns(
            row.id,
            row.headroom_cores_free_millicores,
            row.headroom_memory_available_mib,
            row.headroom_root_disk_free_mib,
            row.headroom_nix_store_disk_free_mib,
            row.headroom_owner_active,
            row.headroom_reported_at,
        )?;
        let live = crate::queries::ci_workers::LiveWorkerHeadroom::resolve(row.status, stored, now);
        results.push(WorkerHeadroomMetric { worker_name: row.name, live });
    }
    Ok(results)
}

pub async fn count_overdue_job_leases(
    connection: &mut crate::ReadConnection<'_>,
    overdue_after: OverdueAfter,
) -> Result<OverdueJobLeases, crate::Error> {
    let overdue_after = time::Duration::try_from(overdue_after.get())
        .unwrap_or_else(|_| unreachable!("OverdueAfter is bounded by OVERDUE_AFTER_MAX"));
    let now = connection.now().get();
    let cutoff = now
        .checked_sub(overdue_after)
        .unwrap_or_else(|| unreachable!("bounded overdue_after fits before {now}"));
    let row: OverdueJobLeasesRow = crate::schema::jobs::table
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::JobState::Leased,
            crate::types::JobState::Running,
            crate::types::JobState::Stopping,
        ]))
        .filter(crate::schema::jobs::lease_expires_at.lt(cutoff))
        .select(OverdueJobLeasesRow::as_select())
        .load_one(connection)
        .await?;
    let count = u64::try_from(row.jobs).unwrap_or_else(|_| unreachable!("{}", row.jobs));
    match (std::num::NonZeroU64::new(count), row.oldest_lease_expires_at) {
        (None, None) => Ok(OverdueJobLeases::None),
        (Some(count), Some(oldest)) => {
            let overdue = now - oldest;
            assert!(overdue > overdue_after, "overdue lease {oldest} must predate cutoff {cutoff}");
            let oldest_overdue_seconds = u64::try_from(overdue.whole_seconds())
                .unwrap_or_else(|_| unreachable!("{overdue}"));
            Ok(OverdueJobLeases::Some { count, oldest_overdue_seconds })
        },
        (None, Some(oldest)) => {
            unreachable!("MIN(lease_expires_at)={oldest} with COUNT(*)=0")
        },
        (Some(count), None) => {
            unreachable!("COUNT(*)={count} with NULL MIN(lease_expires_at)")
        },
    }
}

pub async fn get_project_slug(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<crate::types::ProjectSlug, crate::Error> {
    let row: ProjectSlugRow = crate::schema::projects::table
        .find(project_id)
        .select(ProjectSlugRow::as_select())
        .load_one(connection)
        .await?;
    Ok(row.slug)
}

pub type ProjectSlugByRun =
    std::collections::BTreeMap<crate::types::RunId, crate::types::ProjectSlug>;
pub type WorkerNameById =
    std::collections::BTreeMap<crate::types::WorkerId, crate::types::WorkerName>;

pub async fn get_project_slugs_by_run_ids(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<ProjectSlugByRun, crate::Error> {
    if run_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    assert!(
        run_ids.len() <= usize::from(LOOKUP_IDS_MAX),
        "run_ids len {} exceeds LOOKUP_IDS_MAX ({LOOKUP_IDS_MAX})",
        run_ids.len()
    );
    let limit = u16::try_from(run_ids.len())
        .unwrap_or_else(|_| unreachable!("run_ids len bounded by LOOKUP_IDS_MAX"));
    let rows: Vec<RunProjectSlugRow> = crate::schema::runs::table
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::runs::project_id.eq(crate::schema::projects::id)),
        )
        .filter(crate::schema::runs::id.eq_any(run_ids))
        .select(RunProjectSlugRow::as_select())
        .load_at_most(connection, limit)
        .await?;
    let mut out = std::collections::BTreeMap::new();
    for row in rows {
        out.insert(row.id, row.project.slug);
    }
    assert!(out.len() <= run_ids.len());
    Ok(out)
}

pub async fn get_worker_names_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    worker_ids: &[crate::types::WorkerId],
) -> Result<WorkerNameById, crate::Error> {
    if worker_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    assert!(
        worker_ids.len() <= usize::from(LOOKUP_IDS_MAX),
        "worker_ids len {} exceeds LOOKUP_IDS_MAX ({LOOKUP_IDS_MAX})",
        worker_ids.len()
    );
    let limit = u16::try_from(worker_ids.len())
        .unwrap_or_else(|_| unreachable!("worker_ids len bounded by LOOKUP_IDS_MAX"));
    let rows: Vec<WorkerIdNameRow> = crate::schema::workers::table
        .filter(crate::schema::workers::id.eq_any(worker_ids))
        .select(WorkerIdNameRow::as_select())
        .load_at_most(connection, limit)
        .await?;
    let mut out = std::collections::BTreeMap::new();
    for row in rows {
        out.insert(row.id, row.name);
    }
    assert!(out.len() <= worker_ids.len());
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn overdue_after_accepts_bounds_and_microseconds() {
        let min =
            crate::queries::metrics::OverdueAfter::new(crate::queries::metrics::OVERDUE_AFTER_MIN);
        assert_eq!(min.get(), crate::queries::metrics::OVERDUE_AFTER_MIN);
        let max =
            crate::queries::metrics::OverdueAfter::new(crate::queries::metrics::OVERDUE_AFTER_MAX);
        assert_eq!(max.get(), crate::queries::metrics::OVERDUE_AFTER_MAX);
        let micros = crate::queries::metrics::OverdueAfter::new(
            std::time::Duration::from_secs(60) + std::time::Duration::from_micros(5),
        );
        assert_eq!(micros.get(), std::time::Duration::from_micros(60_000_005));
    }

    #[test]
    #[should_panic = "overdue_after must be at least 1s"]
    fn overdue_after_rejects_under_min() {
        let _ = crate::queries::metrics::OverdueAfter::new(std::time::Duration::from_millis(999));
    }

    #[test]
    #[should_panic = "overdue_after must be at most 24h"]
    fn overdue_after_rejects_over_max() {
        let _ = crate::queries::metrics::OverdueAfter::new(
            crate::queries::metrics::OVERDUE_AFTER_MAX + std::time::Duration::from_micros(1),
        );
    }

    #[test]
    #[should_panic = "overdue_after must have microsecond precision"]
    fn overdue_after_rejects_sub_microsecond() {
        let _ = crate::queries::metrics::OverdueAfter::new(
            std::time::Duration::from_secs(1) + std::time::Duration::from_nanos(1),
        );
    }

    #[test]
    fn overdue_job_leases_count_matches_variant() {
        assert_eq!(crate::queries::metrics::OverdueJobLeases::None.count(), 0);
        let some = crate::queries::metrics::OverdueJobLeases::Some {
            count: std::num::NonZeroU64::new(3).unwrap(),
            oldest_overdue_seconds: 95,
        };
        assert_eq!(some.count(), 3);
    }
}
