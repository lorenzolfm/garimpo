#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PruneOutcome {
    pub pruned_count: usize,
    pub reclaimed_bytes: u64,
    pub kept_bytes: u64,
}

pub const BATCH_GRACE_SECONDS: u32 = 30;

pub async fn tick_batch_scheduler(
    pool: &database::Pool,
) -> Result<database::queries::runs::BatchTickSummary, database::Error> {
    let grace_period = scheduler::GracePeriod::from_seconds(BATCH_GRACE_SECONDS)
        .unwrap_or_else(|_| unreachable!("30s is within GRACE_PERIOD_MAX"));
    let grace_secs = u64::try_from(grace_period.as_duration().whole_seconds())
        .unwrap_or_else(|_| unreachable!("GracePeriod duration is positive"));
    let grace = std::time::Duration::from_secs(grace_secs);
    let (summary, events) = pool
        .write(async move |connection| {
            let summary =
                database::queries::runs::tick_expired_batch_jobs(connection, grace).await?;
            let mut events = Vec::with_capacity(summary.preempted_jobs.len());
            if !summary.preempted_jobs.is_empty() {
                let run_ids: Vec<database::types::RunId> = summary
                    .preempted_jobs
                    .iter()
                    .map(|job| job.run_id)
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let worker_ids: Vec<database::types::WorkerId> = summary
                    .preempted_jobs
                    .iter()
                    .filter_map(|job| job.worker_id)
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let project_slugs =
                    database::queries::metrics::get_project_slugs_by_run_ids(connection, &run_ids)
                        .await?;
                let worker_names =
                    database::queries::metrics::get_worker_names_by_ids(connection, &worker_ids)
                        .await?;
                for job in &summary.preempted_jobs {
                    let Some(project_slug) = project_slugs.get(&job.run_id) else {
                        unreachable!("preempted job run_id references an existing run and project");
                    };
                    let worker_name = job.worker_id.and_then(|id| worker_names.get(&id).cloned());
                    events.push(crate::metrics::TerminalJobEvent {
                        project_slug: project_slug.clone(),
                        check_name: (*job.name).to_owned(),
                        worker_name,
                        state: database::types::JobState::Preempted,
                        started_at: job.started_at,
                        finished_at: job.finished_at,
                    });
                }
            }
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
        let protected_sizes =
            database::queries::runs::list_protected_artifact_sizes(connection).await?;
        let protected_bytes: u64 = protected_sizes.iter().fold(0_u64, |acc, size| {
            let value = u64::try_from(**size)
                .unwrap_or_else(|_| unreachable!("NonNegativeBigint fits in u64"));
            acc.saturating_add(value)
        });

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
