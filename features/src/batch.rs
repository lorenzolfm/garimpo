#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PruneOutcome {
    pub pruned_count: usize,
    pub reclaimed_bytes: u64,
    pub kept_bytes: u64,
}

pub const BATCH_GRACE_SECONDS: u32 = scheduler::DEFAULT_GRACE_PERIOD_SECONDS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchResourceRequest {
    pub cpu_millicores: database::types::PositiveInteger,
    pub memory_mib: database::types::PositiveInteger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchTargetResources<'a> {
    pub name: &'a str,
    pub kind: database::types::BatchKind,
    pub resources: BatchResourceRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchTargetAdmissibilityStatus {
    Admissible,
    Inadmissible,
    Unknown,
}

impl BatchTargetAdmissibilityStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admissible => "admissible",
            Self::Inadmissible => "inadmissible",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchTargetAdmissibility {
    pub status: BatchTargetAdmissibilityStatus,
    pub reason: Option<String>,
}

impl BatchTargetAdmissibility {
    #[must_use]
    pub const fn admissible() -> Self {
        Self { status: BatchTargetAdmissibilityStatus::Admissible, reason: None }
    }

    #[must_use]
    pub const fn unknown() -> Self {
        Self { status: BatchTargetAdmissibilityStatus::Unknown, reason: None }
    }

    #[must_use]
    pub const fn inadmissible(reason: String) -> Self {
        Self { status: BatchTargetAdmissibilityStatus::Inadmissible, reason: Some(reason) }
    }
}

#[must_use]
pub fn format_exceeds_worker_lane(
    target_name: &str,
    requested: BatchResourceRequest,
    worker_name: &str,
    lane: database::types::ci::BatchLaneCapacity,
) -> Option<String> {
    let cpu_over = *requested.cpu_millicores > *lane.max_cpu_millicores;
    let mem_over = *requested.memory_mib > *lane.max_memory_mib;
    match (cpu_over, mem_over) {
        (false, false) => None,
        (true, true) => Some(format!(
            "target '{target_name}' requests {}m CPU and {} MiB memory, exceeding worker \
             '{worker_name}' batch lane limit of {}m CPU and {} MiB memory",
            *requested.cpu_millicores,
            *requested.memory_mib,
            *lane.max_cpu_millicores,
            *lane.max_memory_mib,
        )),
        (true, false) => Some(format!(
            "target '{target_name}' requests {}m CPU, exceeding worker '{worker_name}' batch lane \
             limit of {}m CPU",
            *requested.cpu_millicores, *lane.max_cpu_millicores,
        )),
        (false, true) => Some(format!(
            "target '{target_name}' requests {} MiB memory, exceeding worker '{worker_name}' \
             batch lane limit of {} MiB memory",
            *requested.memory_mib, *lane.max_memory_mib,
        )),
    }
}

#[must_use]
pub fn evaluate_target_admissibility(
    target: BatchTargetResources<'_>,
    workers: &[database::queries::ci_workers::ActiveBatchLaneWorker],
    scheduled_capacity_units: &[&str],
) -> BatchTargetAdmissibility {
    if workers.is_empty() {
        return BatchTargetAdmissibility::unknown();
    }
    for &unit in scheduled_capacity_units {
        if let Some(worker) = workers.iter().find(|worker| worker.name.as_str() == unit)
            && let Some(reason) = format_exceeds_worker_lane(
                target.name,
                target.resources,
                worker.name.as_str(),
                worker.lane,
            )
        {
            return BatchTargetAdmissibility::inadmissible(reason);
        }
    }
    let fits_any = workers.iter().any(|worker| {
        *target.resources.cpu_millicores <= *worker.lane.max_cpu_millicores
            && *target.resources.memory_mib <= *worker.lane.max_memory_mib
    });
    if fits_any {
        return BatchTargetAdmissibility::admissible();
    }
    if workers.len() == 1 {
        let only = &workers[0];
        if let Some(reason) =
            format_exceeds_worker_lane(target.name, target.resources, only.name.as_str(), only.lane)
        {
            return BatchTargetAdmissibility::inadmissible(reason);
        }
    }
    let max_cpu = workers
        .iter()
        .map(|worker| *worker.lane.max_cpu_millicores)
        .max()
        .unwrap_or_else(|| unreachable!("workers is non-empty"));
    let max_mem = workers
        .iter()
        .map(|worker| *worker.lane.max_memory_mib)
        .max()
        .unwrap_or_else(|| unreachable!("workers is non-empty"));
    let cpu_over = *target.resources.cpu_millicores > max_cpu;
    let mem_over = *target.resources.memory_mib > max_mem;
    let reason = match (cpu_over, mem_over) {
        (true, true) => format!(
            "target '{}' requests {}m CPU and {} MiB memory, exceeding every worker batch \
             lane limit (largest available: {max_cpu}m CPU, {max_mem} MiB memory)",
            target.name, *target.resources.cpu_millicores, *target.resources.memory_mib,
        ),
        (true, false) => format!(
            "target '{}' requests {}m CPU, exceeding every worker batch lane limit \
             (largest available: {max_cpu}m CPU)",
            target.name, *target.resources.cpu_millicores,
        ),
        (false, true) => format!(
            "target '{}' requests {} MiB memory, exceeding every worker batch lane limit \
             (largest available: {max_mem} MiB memory)",
            target.name, *target.resources.memory_mib,
        ),
        (false, false) => format!(
            "target '{}' requests {}m CPU and {} MiB memory, which no single worker batch \
             lane can fit (largest available: {max_cpu}m CPU, {max_mem} MiB memory)",
            target.name, *target.resources.cpu_millicores, *target.resources.memory_mib,
        ),
    };
    BatchTargetAdmissibility::inadmissible(reason)
}

#[must_use]
pub fn evaluate_target_row_admissibility(
    target: &database::queries::projects::TargetRow,
    workers: &[database::queries::ci_workers::ActiveBatchLaneWorker],
    schedules: &[database::queries::schedules::ScheduleRow],
) -> Option<BatchTargetAdmissibility> {
    let kind = match target.kind {
        database::types::JobKind::Fuzz => database::types::BatchKind::Fuzz,
        database::types::JobKind::Mutation => database::types::BatchKind::Mutation,
        database::types::JobKind::NixEval
        | database::types::JobKind::NixBuild
        | database::types::JobKind::Step => return None,
    };
    let scheduled_units: Vec<&str> = schedules
        .iter()
        .filter(|schedule| schedule.kind == kind)
        .map(|schedule| schedule.capacity_unit.as_str())
        .collect();
    Some(evaluate_target_admissibility(
        BatchTargetResources {
            name: target.name.as_str(),
            kind,
            resources: BatchResourceRequest {
                cpu_millicores: target.cpu_millicores,
                memory_mib: target.memory_mib,
            },
        },
        workers,
        &scheduled_units,
    ))
}

pub(crate) async fn evaluate_targets_admissibility_for_projects(
    connection: &mut database::ReadConnection<'_>,
    targets: &[database::queries::projects::TargetRow],
) -> Result<
    std::collections::BTreeMap<database::types::TargetId, BatchTargetAdmissibility>,
    database::Error,
> {
    if targets.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let fleet = database::queries::ci_workers::list_active_batch_fleet(connection).await?;
    let mut schedules_by_project: std::collections::BTreeMap<
        database::types::ProjectId,
        Vec<database::queries::schedules::ScheduleRow>,
    > = std::collections::BTreeMap::new();
    if !fleet.lane_workers.is_empty() {
        let project_ids: std::collections::BTreeSet<database::types::ProjectId> =
            targets.iter().map(|target| target.project_id).collect();
        for project_id in project_ids {
            let schedules = database::queries::schedules::list_enabled_schedules_for_project(
                connection, project_id,
            )
            .await?;
            schedules_by_project.insert(project_id, schedules);
        }
    }
    let mut results = std::collections::BTreeMap::new();
    for target in targets {
        let schedules = schedules_by_project.get(&target.project_id).map_or(&[][..], Vec::as_slice);
        if let Some(admissibility) =
            evaluate_target_row_admissibility(target, &fleet.lane_workers, schedules)
        {
            results.insert(target.id, admissibility);
        }
    }
    Ok(results)
}

pub(crate) async fn evaluate_project_targets_admissibility(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    targets: &[database::queries::projects::TargetRow],
) -> Result<
    std::collections::BTreeMap<database::types::TargetId, BatchTargetAdmissibility>,
    database::Error,
> {
    if targets.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let fleet = database::queries::ci_workers::list_active_batch_fleet(connection).await?;
    let schedules = if fleet.lane_workers.is_empty() {
        Vec::new()
    } else {
        database::queries::schedules::list_enabled_schedules_for_project(connection, project_id)
            .await?
    };
    let mut results = std::collections::BTreeMap::new();
    for target in targets {
        if let Some(admissibility) =
            evaluate_target_row_admissibility(target, &fleet.lane_workers, &schedules)
        {
            results.insert(target.id, admissibility);
        }
    }
    Ok(results)
}

#[must_use]
fn check_targets_fit_fleet(
    targets: &[BatchTargetResources<'_>],
    fleet: &database::queries::ci_workers::ActiveBatchFleet,
    schedules: &[database::queries::schedules::ScheduleRow],
) -> Option<String> {
    if targets.is_empty() || fleet.lane_workers.is_empty() {
        return None;
    }
    for &target in targets {
        let scheduled_units: Vec<&str> = schedules
            .iter()
            .filter(|schedule| schedule.kind == target.kind)
            .map(|schedule| schedule.capacity_unit.as_str())
            .collect();
        let admissibility =
            evaluate_target_admissibility(target, &fleet.lane_workers, &scheduled_units);
        if let Some(reason) = admissibility.reason {
            return Some(reason);
        }
    }
    None
}

pub(crate) async fn check_targets_fit_capacity_unit(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    kind: database::types::BatchKind,
    capacity_unit: &database::types::CapacityUnitId,
) -> Result<Option<String>, database::Error> {
    let Ok(worker_name) = database::types::WorkerName::try_from(capacity_unit.as_str().to_owned())
    else {
        return Ok(None);
    };
    let Some(worker) =
        database::queries::ci_workers::get_active_worker_by_name(connection, &worker_name).await?
    else {
        return Ok(None);
    };
    let Some(lane) = worker.capabilities.batch_lane() else {
        return Ok(None);
    };
    let job_kind = kind.into_job_kind();
    let targets =
        database::queries::projects::list_targets_for_project(connection, project_id).await?;
    for target in targets {
        if !target.enabled || target.kind != job_kind {
            continue;
        }
        let requested = BatchResourceRequest {
            cpu_millicores: target.cpu_millicores,
            memory_mib: target.memory_mib,
        };
        if let Some(reason) =
            format_exceeds_worker_lane(target.name.as_str(), requested, worker.name.as_str(), lane)
        {
            return Ok(Some(reason));
        }
    }
    Ok(None)
}

pub(crate) async fn check_config_targets_fit_batch_lanes(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    targets: &[BatchTargetResources<'_>],
) -> Result<Option<String>, database::Error> {
    if targets.is_empty() {
        return Ok(None);
    }
    let fleet = database::queries::ci_workers::list_active_batch_fleet(connection).await?;
    if fleet.lane_workers.is_empty() {
        return Ok(None);
    }
    let schedules =
        database::queries::schedules::list_enabled_schedules_for_project(connection, project_id)
            .await?;
    Ok(check_targets_fit_fleet(targets, &fleet, &schedules))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchTickSummary {
    pub materialized: usize,
    pub slots_started: usize,
    pub idle_started: usize,
    pub slots_completed: usize,
    pub slots_missed: usize,
    pub moved_to_stopping: usize,
    pub preempted: usize,
}

pub async fn tick_batch_scheduler(
    pool: &database::Pool,
) -> Result<BatchTickSummary, database::Error> {
    let grace_period = scheduler::GracePeriod::from_seconds(BATCH_GRACE_SECONDS)
        .unwrap_or_else(|_| unreachable!("30s is within GRACE_PERIOD_MAX"));
    let grace_secs = u64::try_from(grace_period.as_duration().whole_seconds())
        .unwrap_or_else(|_| unreachable!("GracePeriod duration is positive"));
    let grace = std::time::Duration::from_secs(grace_secs);
    let (summary, events) = pool
        .write(async move |connection| {
            let schedule_outcome =
                crate::schedules::tick_schedules_in_tx(connection, grace_period).await?;
            let expired_summary =
                database::queries::runs::tick_expired_batch_jobs(connection, grace).await?;
            crate::notifications::enqueue_runs_notifications(
                connection,
                &expired_summary.concluded_run_ids,
            )
            .await?;
            let mut all_preempted = schedule_outcome.preempted_jobs;
            all_preempted.extend(expired_summary.preempted_jobs);
            let lookups: Vec<(database::types::RunId, crate::metrics::TerminalJobLookup)> =
                all_preempted
                    .iter()
                    .map(|job| {
                        (
                            job.run_id,
                            crate::metrics::TerminalJobLookup {
                                check_name: job.name.clone(),
                                state: database::types::TerminalJobState::Preempted,
                                failure_cause: Some(database::types::FailureCause::Infrastructure),
                                retried: None,
                                worker: Some(database::queries::ci_runs::TerminatedJobWorker {
                                    worker_id: job.worker_id,
                                    started_at: Some(job.started_at),
                                }),
                                finished_at: job.finished_at,
                            },
                        )
                    })
                    .collect();
            let events = crate::metrics::resolve_run_terminal_events(connection, &lookups).await?;
            let summary = BatchTickSummary {
                materialized: schedule_outcome.materialized,
                slots_started: schedule_outcome.slots_started,
                idle_started: schedule_outcome.idle_started,
                slots_completed: schedule_outcome.slots_completed,
                slots_missed: schedule_outcome.slots_missed,
                moved_to_stopping: schedule_outcome
                    .moved_to_stopping
                    .saturating_add(expired_summary.moved_to_stopping),
                preempted: schedule_outcome.preempted.saturating_add(expired_summary.preempted),
            };
            Ok((summary, events))
        })
        .await?;
    crate::metrics::record_terminal_events(&events);
    Ok(summary)
}

pub async fn prune_expired_artifacts(
    pool: &database::Pool,
    policy: artifacts::retention::RetentionPolicy,
) -> Result<PruneOutcome, database::Error> {
    pool.write(async move |connection| {
        let now = connection.now();
        let rows = database::queries::runs::list_retention_artifacts(connection).await?;
        let protected_bytes =
            database::queries::runs::sum_protected_artifact_bytes(connection).await?;

        let mutation_job_ids: Vec<database::types::JobId> = rows
            .iter()
            .filter(|row| row.kind == database::types::ArtifactKind::MutationReport)
            .map(|row| row.job_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let job_groups: std::collections::BTreeMap<
            database::types::JobId,
            database::queries::runs::JobGroupRow,
        > = database::queries::runs::list_job_groups(connection, &mutation_job_ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect();

        let mut records = Vec::with_capacity(rows.len());
        let mut path_to_id = std::collections::BTreeMap::new();
        for row in &rows {
            let scoped_path = format!("job-{}/{}", *row.job_id, &*row.relative_path);
            let Ok(path) = artifacts::layout::RelativePath::parse(&scoped_path) else {
                tracing::warn!(
                    artifact_id = *row.id,
                    relative_path = &*row.relative_path,
                    "skipping artifact row with unparseable relative_path during retention"
                );
                continue;
            };
            let kind = match row.kind {
                database::types::ArtifactKind::Crash => artifacts::retention::ArtifactKind::Crash {
                    acknowledged_at: row.acknowledged_at,
                },
                database::types::ArtifactKind::CorpusSummary => {
                    artifacts::retention::ArtifactKind::Corpus
                },
                database::types::ArtifactKind::MutationReport => {
                    let group_key = match job_groups.get(&row.job_id) {
                        Some(group) => match group.target_id {
                            Some(target_id) => format!("target-{}", *target_id),
                            None => format!("job-name-{}", &*group.name),
                        },
                        None => unreachable!("job_artifacts.job_id references an existing job"),
                    };
                    artifacts::retention::ArtifactKind::MutationReport { group_key }
                },
                database::types::ArtifactKind::JunitReport => {
                    artifacts::retention::ArtifactKind::Log
                },
                database::types::ArtifactKind::StepArtifact => {
                    artifacts::retention::ArtifactKind::StepArtifact
                },
            };
            let size_bytes = u64::try_from(*row.size_bytes)
                .unwrap_or_else(|_| unreachable!("NonNegativeBigint fits in u64"));
            let previous = path_to_id.insert(path.clone(), row.id);
            assert!(previous.is_none());
            records.push(artifacts::retention::ArtifactRecord {
                path,
                kind,
                created_at: row.created_at,
                size_bytes,
            });
        }

        let adjusted_policy = artifacts::retention::RetentionPolicy {
            max_total_bytes: policy
                .max_total_bytes
                .map(|limit| limit.saturating_sub(protected_bytes)),
            ..policy
        };
        let plan = artifacts::retention::plan_pruning(&records, now.get(), adjusted_policy);
        let ids_to_delete: Vec<database::types::JobArtifactId> = plan
            .prune
            .iter()
            .filter_map(|candidate| path_to_id.get(&candidate.path).copied())
            .collect();
        let pruned_count =
            database::queries::runs::delete_artifacts_by_ids(connection, &ids_to_delete).await?;
        Ok(PruneOutcome {
            pruned_count,
            reclaimed_bytes: plan.reclaimed_bytes,
            kept_bytes: plan.kept_bytes.saturating_add(protected_bytes),
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    fn pos(value: i32) -> database::types::PositiveInteger {
        database::types::PositiveInteger::try_from(value).unwrap()
    }

    fn worker(
        name: &str,
        cpu: i32,
        mem: i32,
    ) -> database::queries::ci_workers::ActiveBatchLaneWorker {
        database::queries::ci_workers::ActiveBatchLaneWorker {
            name: database::types::WorkerName::try_from(name.to_owned()).unwrap(),
            lane: database::types::ci::BatchLaneCapacity {
                max_cpu_millicores: pos(cpu),
                max_memory_mib: pos(mem),
            },
        }
    }

    fn target(
        name: &str,
        kind: database::types::BatchKind,
        cpu: i32,
        mem: i32,
    ) -> super::BatchTargetResources<'_> {
        super::BatchTargetResources {
            name,
            kind,
            resources: super::BatchResourceRequest {
                cpu_millicores: pos(cpu),
                memory_mib: pos(mem),
            },
        }
    }

    #[test]
    fn evaluate_target_admissibility_unknown_when_no_reporting_workers() {
        let result = super::evaluate_target_admissibility(
            target("garimpo-mutants", database::types::BatchKind::Mutation, 8000, 4096),
            &[],
            &[],
        );
        assert_eq!(result, super::BatchTargetAdmissibility::unknown());
        assert_eq!(result.status.as_str(), "unknown");
    }

    #[test]
    fn evaluate_target_admissibility_admissible_when_fitting_homelab_lane() {
        let workers = [worker("homelab-2", 2000, 1536)];
        let result = super::evaluate_target_admissibility(
            target("fuzz_parser", database::types::BatchKind::Fuzz, 2000, 1536),
            &workers,
            &["homelab-2"],
        );
        assert_eq!(result, super::BatchTargetAdmissibility::admissible());
        assert_eq!(result.status.as_str(), "admissible");
    }

    #[test]
    fn evaluate_target_admissibility_flags_garimpo_mutants_against_2000m_1536mi_lane() {
        let workers = [worker("homelab-2", 2000, 1536)];
        let result = super::evaluate_target_admissibility(
            target("garimpo-mutants", database::types::BatchKind::Mutation, 8000, 4096),
            &workers,
            &[],
        );
        assert_eq!(result.status, super::BatchTargetAdmissibilityStatus::Inadmissible);
        let reason = result.reason.as_deref().unwrap();
        assert!(reason.contains("garimpo-mutants"), "unexpected reason: {reason}");
        assert!(reason.contains("8000m CPU"), "unexpected reason: {reason}");
        assert!(reason.contains("4096 MiB memory"), "unexpected reason: {reason}");
        assert!(reason.contains("2000m CPU"), "unexpected reason: {reason}");
        assert!(reason.contains("1536 MiB memory"), "unexpected reason: {reason}");
    }

    #[test]
    fn evaluate_target_admissibility_checks_scheduled_worker_even_if_larger_worker_exists() {
        let workers = [worker("homelab-2", 2000, 1536), worker("desktop-1", 8000, 8192)];
        let result = super::evaluate_target_admissibility(
            target("garimpo-mutants", database::types::BatchKind::Mutation, 4000, 2048),
            &workers,
            &["homelab-2"],
        );
        assert_eq!(result.status, super::BatchTargetAdmissibilityStatus::Inadmissible);
        let reason = result.reason.as_deref().unwrap();
        assert!(reason.contains("homelab-2"), "unexpected reason: {reason}");
    }

    #[test]
    fn check_targets_fit_fleet_still_rejects_in_mixed_fleet_with_unreported_worker() {
        let fleet = database::queries::ci_workers::ActiveBatchFleet {
            lane_workers: vec![worker("homelab-2", 2000, 1536)],
            has_unreported_worker: true,
        };
        let targets = [target("garimpo-mutants", database::types::BatchKind::Mutation, 8000, 4096)];
        let reason = super::check_targets_fit_fleet(&targets, &fleet, &[]);
        assert!(reason.is_some());
        let reason = reason.unwrap();
        assert!(reason.contains("2000m CPU"), "unexpected reason: {reason}");
        assert!(reason.contains("1536 MiB memory"), "unexpected reason: {reason}");
    }

    #[test]
    fn check_targets_fit_fleet_allows_fitting_target_in_mixed_fleet() {
        let fleet = database::queries::ci_workers::ActiveBatchFleet {
            lane_workers: vec![worker("homelab-2", 2000, 1536)],
            has_unreported_worker: true,
        };
        let targets = [target("fuzz_parser", database::types::BatchKind::Fuzz, 1000, 1024)];
        assert_eq!(super::check_targets_fit_fleet(&targets, &fleet, &[]), None);
    }

    #[test]
    fn check_targets_fit_fleet_allows_cold_start_with_no_reporting_workers() {
        let fleet = database::queries::ci_workers::ActiveBatchFleet {
            lane_workers: Vec::new(),
            has_unreported_worker: true,
        };
        let targets = [target("garimpo-mutants", database::types::BatchKind::Mutation, 8000, 4096)];
        assert_eq!(super::check_targets_fit_fleet(&targets, &fleet, &[]), None);
    }
}
