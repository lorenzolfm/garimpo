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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchTargetAdmissibility {
    Admissible,
    Inadmissible(String),
    Unknown,
}

impl BatchTargetAdmissibility {
    #[must_use]
    pub const fn status(&self) -> &'static str {
        match self {
            Self::Admissible => "admissible",
            Self::Inadmissible(_) => "inadmissible",
            Self::Unknown => "unknown",
        }
    }

    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Inadmissible(reason) => Some(reason),
            Self::Admissible | Self::Unknown => None,
        }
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
    fleet: &database::queries::ci_workers::ActiveBatchFleet,
    scheduled: &[&database::queries::ci_workers::ActiveBatchLaneWorker],
) -> BatchTargetAdmissibility {
    let workers = &fleet.lane_workers;
    assert!(workers.len() <= usize::from(database::queries::ci_workers::ACTIVE_BATCH_WORKERS_MAX));
    assert!(scheduled.len() <= workers.len());
    for worker in scheduled {
        if let Some(reason) = format_exceeds_worker_lane(
            target.name,
            target.resources,
            worker.name.as_str(),
            worker.lane,
        ) {
            return BatchTargetAdmissibility::Inadmissible(reason);
        }
    }
    if workers.is_empty() || fleet.truncated {
        return BatchTargetAdmissibility::Unknown;
    }
    let fits_any = workers.iter().any(|worker| {
        *target.resources.cpu_millicores <= *worker.lane.max_cpu_millicores
            && *target.resources.memory_mib <= *worker.lane.max_memory_mib
    });
    if fits_any {
        return BatchTargetAdmissibility::Admissible;
    }
    if workers.len() == 1 {
        let only = &workers[0];
        if let Some(reason) =
            format_exceeds_worker_lane(target.name, target.resources, only.name.as_str(), only.lane)
        {
            return BatchTargetAdmissibility::Inadmissible(reason);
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
    BatchTargetAdmissibility::Inadmissible(reason)
}

type ScheduledLanes<'a> = std::collections::BTreeMap<
    (database::types::ProjectId, database::types::BatchKind),
    Vec<&'a database::queries::ci_workers::ActiveBatchLaneWorker>,
>;

async fn scheduled_lanes<'a>(
    connection: &mut database::ReadConnection<'_>,
    project_ids: &[database::types::ProjectId],
    fleet: &'a database::queries::ci_workers::ActiveBatchFleet,
) -> Result<ScheduledLanes<'a>, database::Error> {
    let mut lanes = ScheduledLanes::new();
    if fleet.lane_workers.is_empty() {
        return Ok(lanes);
    }
    let workers: std::collections::BTreeMap<_, _> =
        fleet.lane_workers.iter().map(|worker| (worker.name.as_str(), worker)).collect();
    assert_eq!(workers.len(), fleet.lane_workers.len());
    let units: Vec<database::types::CapacityUnitId> = workers
        .keys()
        .map(|name| {
            name.parse().unwrap_or_else(|_| unreachable!("worker names are capacity units"))
        })
        .collect();
    for batch in project_ids.chunks(usize::from(database::queries::schedules::LANE_PROJECTS_MAX)) {
        let schedules =
            database::queries::schedules::list_scheduled_lanes(connection, batch, &units).await?;
        for schedule in schedules {
            let worker = workers[schedule.capacity_unit.as_str()];
            lanes.entry((schedule.project_id, schedule.kind)).or_default().push(worker);
        }
    }
    Ok(lanes)
}

pub(crate) async fn evaluate_targets_admissibility_for_projects<'a>(
    connection: &mut database::ReadConnection<'_>,
    targets: impl Iterator<Item = &'a database::queries::projects::TargetRow> + Clone,
) -> Result<
    std::collections::BTreeMap<database::types::TargetId, BatchTargetAdmissibility>,
    database::Error,
> {
    let projects: std::collections::BTreeSet<_> =
        targets.clone().map(|target| target.project_id).collect();
    let mut results = std::collections::BTreeMap::new();
    if projects.is_empty() {
        return Ok(results);
    }
    let project_ids: Vec<_> = projects.into_iter().collect();
    let fleet = database::queries::ci_workers::list_active_batch_fleet(connection).await?;
    let lanes = scheduled_lanes(connection, &project_ids, &fleet).await?;
    for target in targets {
        let kind = match target.kind {
            database::types::JobKind::Fuzz => database::types::BatchKind::Fuzz,
            database::types::JobKind::Mutation => database::types::BatchKind::Mutation,
            database::types::JobKind::NixEval
            | database::types::JobKind::NixBuild
            | database::types::JobKind::Step => unreachable!("targets_batch_kind constraint"),
        };
        let request = BatchTargetResources {
            name: target.name.as_str(),
            kind,
            resources: BatchResourceRequest {
                cpu_millicores: target.cpu_millicores,
                memory_mib: target.memory_mib,
            },
        };
        let scheduled = lanes.get(&(target.project_id, kind)).map_or(&[][..], Vec::as_slice);
        let decision = evaluate_target_admissibility(request, &fleet, scheduled);
        assert!(results.insert(target.id, decision).is_none());
    }
    Ok(results)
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
    let lanes = scheduled_lanes(connection, &[project_id], &fleet).await?;
    for &target in targets {
        let scheduled = lanes.get(&(project_id, target.kind)).map_or(&[][..], Vec::as_slice);
        if let BatchTargetAdmissibility::Inadmissible(reason) =
            evaluate_target_admissibility(target, &fleet, scheduled)
        {
            return Ok(Some(reason));
        }
    }
    Ok(None)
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

    fn fleet(
        lane_workers: Vec<database::queries::ci_workers::ActiveBatchLaneWorker>,
    ) -> database::queries::ci_workers::ActiveBatchFleet {
        database::queries::ci_workers::ActiveBatchFleet { lane_workers, truncated: false }
    }

    #[test]
    fn evaluate_target_admissibility_unknown_when_no_reporting_workers() {
        let result = super::evaluate_target_admissibility(
            target("garimpo-mutants", database::types::BatchKind::Mutation, 8000, 4096),
            &fleet(vec![]),
            &[],
        );
        assert_eq!(result, super::BatchTargetAdmissibility::Unknown);
        assert_eq!(result.status(), "unknown");
    }

    #[test]
    fn evaluate_target_admissibility_admissible_when_fitting_cluster_lane() {
        let workers = fleet(vec![worker("ci-server", 2000, 1536)]);
        let result = super::evaluate_target_admissibility(
            target("fuzz_parser", database::types::BatchKind::Fuzz, 2000, 1536),
            &workers,
            &[&workers.lane_workers[0]],
        );
        assert_eq!(result, super::BatchTargetAdmissibility::Admissible);
        assert_eq!(result.status(), "admissible");
    }

    #[test]
    fn evaluate_target_admissibility_flags_garimpo_mutants_against_2000m_1536mi_lane() {
        let workers = fleet(vec![worker("ci-server", 2000, 1536)]);
        let result = super::evaluate_target_admissibility(
            target("garimpo-mutants", database::types::BatchKind::Mutation, 8000, 4096),
            &workers,
            &[],
        );
        assert_eq!(result.status(), "inadmissible");
        let reason = result.reason().unwrap();
        assert!(reason.contains("garimpo-mutants"), "unexpected reason: {reason}");
        assert!(reason.contains("8000m CPU"), "unexpected reason: {reason}");
        assert!(reason.contains("4096 MiB memory"), "unexpected reason: {reason}");
        assert!(reason.contains("2000m CPU"), "unexpected reason: {reason}");
        assert!(reason.contains("1536 MiB memory"), "unexpected reason: {reason}");
    }

    #[test]
    fn evaluate_target_admissibility_checks_scheduled_worker_even_if_larger_worker_exists() {
        let workers = fleet(vec![worker("ci-server", 2000, 1536), worker("desktop-1", 8000, 8192)]);
        let result = super::evaluate_target_admissibility(
            target("garimpo-mutants", database::types::BatchKind::Mutation, 4000, 2048),
            &workers,
            &[&workers.lane_workers[0]],
        );
        assert_eq!(result.status(), "inadmissible");
        let reason = result.reason().unwrap();
        assert!(reason.contains("ci-server"), "unexpected reason: {reason}");
    }

    #[test]
    fn incomplete_fleet_only_proves_known_schedule_violations() {
        let mut workers = fleet(vec![worker("small", 2000, 1536)]);
        workers.truncated = true;
        let request = target("mutants", database::types::BatchKind::Mutation, 8000, 4096);
        assert_eq!(
            super::evaluate_target_admissibility(request, &workers, &[]),
            super::BatchTargetAdmissibility::Unknown,
        );
        let scheduled = [&workers.lane_workers[0]];
        let decision = super::evaluate_target_admissibility(request, &workers, &scheduled);
        assert!(decision.reason().unwrap().contains("small"));
    }

    #[test]
    fn cpu_and_memory_must_fit_the_same_lane() {
        let workers = fleet(vec![worker("cpu", 8000, 1536), worker("memory", 2000, 8192)]);
        let request = target("mutants", database::types::BatchKind::Mutation, 8000, 4096);
        let decision = super::evaluate_target_admissibility(request, &workers, &[]);
        assert!(decision.reason().unwrap().contains("no single worker"));
    }
}
