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
    let workers = &fleet.lane_workers;
    let workers_by_name: std::collections::BTreeMap<&str, database::types::ci::BatchLaneCapacity> =
        workers.iter().map(|worker| (worker.name.as_str(), worker.lane)).collect();
    let schedules =
        database::queries::schedules::list_enabled_schedules_for_project(connection, project_id)
            .await?;
    for target in targets {
        for schedule in &schedules {
            if schedule.kind != target.kind {
                continue;
            }
            if let Some(&lane) = workers_by_name.get(schedule.capacity_unit.as_str())
                && let Some(reason) = format_exceeds_worker_lane(
                    target.name,
                    target.resources,
                    schedule.capacity_unit.as_str(),
                    lane,
                )
            {
                return Ok(Some(reason));
            }
        }
    }
    if fleet.has_unreported_worker {
        return Ok(None);
    }
    for target in targets {
        let fits_any = workers.iter().any(|worker| {
            *target.resources.cpu_millicores <= *worker.lane.max_cpu_millicores
                && *target.resources.memory_mib <= *worker.lane.max_memory_mib
        });
        if fits_any {
            continue;
        }
        if workers.len() == 1 {
            let only = &workers[0];
            if let Some(reason) = format_exceeds_worker_lane(
                target.name,
                target.resources,
                only.name.as_str(),
                only.lane,
            ) {
                return Ok(Some(reason));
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
        return Ok(Some(reason));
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
