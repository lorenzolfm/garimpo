pub const LIST_LIMIT_DEFAULT: u16 = 50;
pub const LIST_LIMIT_MAX: u16 = database::queries::ci_runs::LIST_RUNS_LIMIT_MAX;
const REAP_BATCH: std::num::NonZeroU16 = std::num::NonZeroU16::new(32).unwrap();

const _: () = assert!(LIST_LIMIT_DEFAULT >= 1 && LIST_LIMIT_DEFAULT <= LIST_LIMIT_MAX);

pub async fn trigger_run(
    pool: &database::Pool,
    input: &database::queries::ci_runs::CreateRunInput,
) -> Result<database::queries::ci_runs::CreateRunOutcome, database::Error> {
    let input = input.clone();
    let (outcome, project_slug) = pool
        .write(async move |connection| {
            let outcome = database::queries::ci_runs::create_run(connection, &input).await?;
            let project_slug =
                if let database::queries::ci_runs::CreateRunOutcome::Created(ref created) = outcome
                {
                    Some(
                        database::queries::metrics::get_project_slug(
                            connection,
                            created.run.project_id,
                        )
                        .await?,
                    )
                } else {
                    None
                };
            Ok((outcome, project_slug))
        })
        .await?;
    if let database::queries::ci_runs::CreateRunOutcome::Created(ref created) = outcome {
        let span = tracing::Span::current();
        span.record("run_id", *created.run.id);
        if let Some(job) = created.jobs.first() {
            span.record("job_id", *job.id);
        }
        if let Some(slug) = project_slug {
            span.record("project", &*slug);
        }
    }
    Ok(outcome)
}

pub(crate) async fn release_run_in_tx(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
) -> Result<Option<database::queries::ci_runs::RunWithJobs>, database::Error> {
    let Some(released) = database::queries::ci_runs::release_held_run(connection, run_id).await?
    else {
        return Ok(None);
    };
    crate::github::enqueue_rerun_reports(connection, &released.run, released.jobs.iter()).await?;
    tracing::info!(
        run_id = *run_id,
        project_id = *released.run.project_id,
        head_sha = released.run.head_sha.as_str(),
        "released a held run"
    );
    Ok(Some(released))
}

pub(crate) async fn release_run_for_commit_in_tx(
    connection: &mut database::WriteConnection<'_>,
    project_id: database::types::ProjectId,
    head_sha: database::types::Commit,
) -> Result<Option<database::queries::ci_runs::RunWithJobs>, database::Error> {
    let lookup = database::queries::ci_runs::HeldRunLookup::Commit(head_sha);
    match database::queries::ci_runs::find_held_run(connection, project_id, lookup).await? {
        Some(held) => release_run_in_tx(connection, held.id).await,
        None => Ok(None),
    }
}

#[must_use]
#[derive(Debug)]
pub enum ReleaseRunOutcome {
    Released(Box<database::queries::ci_runs::RunWithJobs>),
    NoHeldRun,
}

pub async fn release_run_for_commit(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    head_sha: database::types::Commit,
) -> Result<ReleaseRunOutcome, database::Error> {
    let released = pool
        .write(async move |connection| {
            let project =
                database::queries::ci_projects::find_project_by_id(connection, project_id).await?;
            if !project.is_some_and(|project| project.enabled) {
                return Ok(None);
            }
            release_run_for_commit_in_tx(connection, project_id, head_sha).await
        })
        .await?;
    Ok(match released {
        Some(released) => {
            tracing::Span::current().record("run_id", *released.run.id);
            ReleaseRunOutcome::Released(Box::new(released))
        },
        None => ReleaseRunOutcome::NoHeldRun,
    })
}

#[must_use]
pub enum GetRunOutcome {
    Found(Box<RunDetail>),
    NotFound,
}

pub struct RunDetail {
    pub run: database::queries::ci_runs::RunRecord,
    pub jobs: Vec<database::queries::ci_runs::JobRecord>,
    pub deploy_waits: database::queries::ci_runs::DeployWaits,
    pub wait_reasons: database::queries::ci_runs::JobWaitReasons,
    pub measured_sizes: database::queries::job_resources::JobMeasuredSizes,
    pub expected_sizes: database::queries::job_resources::JobExpectedSizes,
    pub annotations: Vec<database::queries::ci_runs::RunAnnotationRecord>,
    pub earlier_attempts: database::queries::retries::EarlierAttempts,
    pub mcp_actions: Vec<database::queries::mcp_actions::RunAction>,
}

pub async fn get_run(
    pool: &database::Pool,
    run_id: database::types::RunId,
) -> Result<GetRunOutcome, database::Error> {
    let (found, project_slug) = pool
        .read(async move |connection| {
            let Some(run) = database::queries::ci_runs::get_run(connection, run_id).await? else {
                return Ok((None, None));
            };
            let project_slug =
                database::queries::metrics::get_project_slug(connection, run.run.project_id)
                    .await?;
            let mcp_actions = database::queries::mcp_actions::recent(connection, run_id).await?;
            let detail = RunDetail {
                run: run.run,
                jobs: run.jobs,
                deploy_waits: run.deploy_waits,
                wait_reasons: run.wait_reasons,
                measured_sizes: run.measured_sizes,
                expected_sizes: run.expected_sizes,
                annotations: run.annotations,
                earlier_attempts: run.earlier_attempts,
                mcp_actions,
            };
            Ok((Some(detail), Some(project_slug)))
        })
        .await?;
    if let Some(slug) = project_slug {
        tracing::Span::current().record("project", &*slug);
    }
    Ok(match found {
        Some(run) => GetRunOutcome::Found(Box::new(run)),
        None => GetRunOutcome::NotFound,
    })
}

#[must_use]
pub enum ListRunAnnotationsOutcome {
    Found(database::queries::ci_runs::RunAnnotationsSnapshot),
    NotFound,
}

pub async fn list_run_annotations(
    pool: &database::Pool,
    run_id: database::types::RunId,
) -> Result<ListRunAnnotationsOutcome, database::Error> {
    let found = pool
        .read(async move |connection| {
            database::queries::ci_runs::get_run_annotations(connection, run_id).await
        })
        .await?;
    Ok(match found {
        Some(snapshot) => ListRunAnnotationsOutcome::Found(snapshot),
        None => ListRunAnnotationsOutcome::NotFound,
    })
}

pub async fn list_runs(
    pool: &database::Pool,
    filters: database::queries::ci_runs::RunListFilters,
    before_id: Option<database::types::RunId>,
    limit: std::num::NonZeroU16,
) -> Result<database::Page<database::queries::ci_runs::RunRecord>, database::Error> {
    assert!(
        limit.get() <= LIST_LIMIT_MAX,
        "list_runs limit {} exceeds {}",
        limit.get(),
        LIST_LIMIT_MAX,
    );
    pool.read(async move |connection| {
        database::queries::ci_runs::list_runs(connection, &filters, before_id, limit).await
    })
    .await
}

pub(crate) async fn conclude_cancelled_run(
    connection: &mut database::WriteConnection<'_>,
    run: &database::queries::ci_runs::RunWithJobs,
    newly_cancelled: &[database::queries::ci_runs::JobRecord],
) -> Result<Vec<crate::metrics::TerminalJobEvent>, database::Error> {
    assert!(
        run.run.lifecycle.is_terminal(),
        "cancelled run {} must be terminal before its checks conclude",
        *run.run.id,
    );
    let github_triggered = crate::github::is_github_triggered(run.run.trigger.event());
    let reports: Vec<(database::types::JobId, crate::github::CheckRunStage)> = run
        .jobs
        .iter()
        .filter(|job| {
            matches!(job.lifecycle, database::queries::ci_runs::JobLifecycle::Cancelled { .. })
                && (github_triggered || job.github_check_run_id.is_some())
        })
        .map(|job| (job.id, crate::github::CheckRunStage::Completed))
        .collect();
    crate::github::enqueue_check_run_reports(connection, &reports).await?;
    if github_triggered || run.run.github_check_run_id.is_some() {
        crate::github::enqueue_run_check_run_report(
            connection,
            run.run.id,
            crate::github::CheckRunStage::Completed,
        )
        .await?;
    }
    crate::notifications::enqueue_run_notifications(connection, run.run.id, run.run.project_id)
        .await?;
    let lookups: Vec<crate::metrics::TerminalJobLookup> = newly_cancelled
        .iter()
        .map(|job| {
            let database::queries::ci_runs::JobLifecycle::Cancelled {
                leased_by,
                started_at,
                finished_at,
                ..
            } = job.lifecycle
            else {
                unreachable!("newly cancelled job holds Cancelled lifecycle");
            };
            let worker = leased_by.map(|(worker_id, _)| {
                database::queries::ci_runs::TerminatedJobWorker { worker_id, started_at }
            });
            if started_at.is_some() {
                assert!(worker.is_some(), "started job must have a worker_id");
            }
            crate::metrics::TerminalJobLookup {
                check_name: job.name.clone(),
                state: database::types::TerminalJobState::Cancelled,
                failure_cause: None,
                retried: None,
                worker,
                finished_at,
            }
        })
        .collect();
    crate::metrics::resolve_project_terminal_events(connection, run.run.project_id, &lookups).await
}

pub(crate) async fn cancel_run_in_tx(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
    reason: database::types::RunCancelReason,
) -> Result<
    (
        database::queries::ci_runs::CancelRunOutcome,
        Option<database::types::ProjectSlug>,
        Vec<crate::metrics::TerminalJobEvent>,
    ),
    database::Error,
> {
    let detailed =
        database::queries::ci_runs::cancel_run_detailed(connection, run_id, reason).await?;
    match detailed {
        database::queries::ci_runs::CancelRunDetailedOutcome::Cancelled {
            run,
            newly_cancelled,
        } => {
            let events = conclude_cancelled_run(connection, &run, &newly_cancelled).await?;
            let project_slug = if let Some(first) = events.first() {
                first.project_slug.clone()
            } else {
                database::queries::metrics::get_project_slug(connection, run.run.project_id).await?
            };
            Ok((
                database::queries::ci_runs::CancelRunOutcome::Cancelled(run),
                Some(project_slug),
                events,
            ))
        },
        database::queries::ci_runs::CancelRunDetailedOutcome::AlreadyTerminal => {
            Ok((database::queries::ci_runs::CancelRunOutcome::AlreadyTerminal, None, Vec::new()))
        },
        database::queries::ci_runs::CancelRunDetailedOutcome::NotFound => {
            Ok((database::queries::ci_runs::CancelRunOutcome::NotFound, None, Vec::new()))
        },
    }
}

pub async fn cancel_run(
    pool: &database::Pool,
    run_id: database::types::RunId,
    reason: database::types::RunCancelReason,
) -> Result<database::queries::ci_runs::CancelRunOutcome, database::Error> {
    let (outcome, project_slug, events) = pool
        .write(async move |connection| cancel_run_in_tx(connection, run_id, reason).await)
        .await?;
    if let Some(slug) = project_slug {
        tracing::Span::current().record("project", &*slug);
    }
    crate::metrics::record_terminal_events(&events);
    Ok(outcome)
}

pub(crate) async fn rerun_run_in_tx(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
    mode: database::queries::ci_runs::RerunRunMode,
) -> Result<
    (database::queries::ci_runs::RerunRunOutcome, Option<database::types::ProjectSlug>),
    database::Error,
> {
    let outcome = database::queries::ci_runs::rerun_run(connection, run_id, mode).await?;
    if let database::queries::ci_runs::RerunRunOutcome::Requeued(ref requeued) = outcome {
        assert_eq!(requeued.run.id, run_id);
        let queued = requeued.jobs.iter().filter(|job| {
            matches!(job.lifecycle, database::queries::ci_runs::JobLifecycle::Queued { .. })
        });
        crate::github::enqueue_rerun_reports(connection, &requeued.run, queued).await?;
        let slug =
            database::queries::metrics::get_project_slug(connection, requeued.run.project_id)
                .await?;
        return Ok((outcome, Some(slug)));
    }
    Ok((outcome, None))
}

pub async fn rerun_run(
    pool: &database::Pool,
    run_id: database::types::RunId,
    mode: database::queries::ci_runs::RerunRunMode,
) -> Result<database::queries::ci_runs::RerunRunOutcome, database::Error> {
    let (outcome, project_slug) =
        pool.write(async move |connection| rerun_run_in_tx(connection, run_id, mode).await).await?;
    if let Some(slug) = project_slug {
        tracing::Span::current().record("project", &*slug);
    }
    Ok(outcome)
}

pub(crate) async fn rerun_job_in_tx(
    connection: &mut database::WriteConnection<'_>,
    job_id: database::types::JobId,
) -> Result<
    (database::queries::ci_runs::RerunJobOutcome, Option<database::types::ProjectSlug>),
    database::Error,
> {
    rerun_job_with_options_in_tx(
        connection,
        job_id,
        database::queries::ci_runs::RerunJobScope::WithDownstream,
    )
    .await
}

pub(crate) async fn rerun_job_with_options_in_tx(
    connection: &mut database::WriteConnection<'_>,
    job_id: database::types::JobId,
    scope: database::queries::ci_runs::RerunJobScope,
) -> Result<
    (database::queries::ci_runs::RerunJobOutcome, Option<database::types::ProjectSlug>),
    database::Error,
> {
    let outcome =
        database::queries::ci_runs::rerun_job_with_options(connection, job_id, scope).await?;
    if let database::queries::ci_runs::RerunJobOutcome::Requeued { job, requeued_dependents, run } =
        &outcome
    {
        assert_eq!(job.id, job_id);
        let queued = std::iter::once(job.as_ref()).chain(requeued_dependents);
        crate::github::enqueue_rerun_reports(connection, run, queued).await?;
        let slug = database::queries::metrics::get_project_slug(connection, run.project_id).await?;
        return Ok((outcome, Some(slug)));
    }
    Ok((outcome, None))
}

pub async fn rerun_job(
    pool: &database::Pool,
    job_id: database::types::JobId,
) -> Result<database::queries::ci_runs::RerunJobOutcome, database::Error> {
    rerun_job_with_options(pool, job_id, database::queries::ci_runs::RerunJobScope::WithDownstream)
        .await
}

pub async fn rerun_job_with_options(
    pool: &database::Pool,
    job_id: database::types::JobId,
    scope: database::queries::ci_runs::RerunJobScope,
) -> Result<database::queries::ci_runs::RerunJobOutcome, database::Error> {
    let (outcome, project_slug) = pool
        .write(async move |connection| {
            rerun_job_with_options_in_tx(connection, job_id, scope).await
        })
        .await?;
    if let database::queries::ci_runs::RerunJobOutcome::Requeued { ref job, ref run, .. } = outcome
    {
        let span = tracing::Span::current();
        span.record("run_id", *run.id);
        span.record("job_id", *job.id);
        if let Some(slug) = project_slug {
            span.record("project", &*slug);
        }
    }
    Ok(outcome)
}

#[must_use]
pub enum LeaseAssignmentOutcome {
    Assigned {
        leased: Box<database::queries::ci_runs::LeasedJob>,
        project: Box<database::queries::ci_projects::Project>,
        secrets: Vec<crate::ci_projects::DecryptedSecret>,
    },
    NoEligibleJob,
    WorkerNotEligible,
    AtCapacity,
}

pub(crate) async fn report_deploy_waits(
    connection: &mut database::WriteConnection<'_>,
    changed: impl IntoIterator<Item = (database::types::RunId, database::types::JobName)>,
) -> Result<(), database::Error> {
    let mut by_run: std::collections::BTreeMap<
        database::types::RunId,
        Vec<database::types::JobName>,
    > = std::collections::BTreeMap::new();
    for (run_id, name) in changed {
        by_run.entry(run_id).or_default().push(name);
    }
    for (run_id, names) in by_run {
        let waits =
            database::queries::ci_runs::deploy_waits_begun_by(connection, run_id, &names).await?;
        let Some(first) = waits.first() else {
            continue;
        };
        let reports: Vec<_> = waits
            .iter()
            .filter(|wait| wait.github_check_run_id.is_some())
            .map(|wait| (wait.id, crate::github::CheckRunStage::Queued))
            .collect();
        crate::github::enqueue_check_run_reports(connection, &reports).await?;
        if first.run_github_check_run_id.is_some() {
            crate::github::enqueue_run_check_run_report(
                connection,
                run_id,
                crate::github::CheckRunStage::InProgress,
            )
            .await?;
        }
    }
    Ok(())
}

pub async fn lease_job(
    pool: &database::Pool,
    cipher: std::sync::Arc<seal::Cipher>,
    worker_id: database::types::WorkerId,
    lease_ttl: database::queries::ci_runs::LeaseTtl,
) -> Result<LeaseAssignmentOutcome, crate::ci_projects::SecretError> {
    lease_job_in_lane(
        pool,
        cipher,
        worker_id,
        lease_ttl,
        database::queries::ci_runs::LeaseRequestLane::Any,
    )
    .await
}

pub async fn lease_job_in_lane(
    pool: &database::Pool,
    cipher: std::sync::Arc<seal::Cipher>,
    worker_id: database::types::WorkerId,
    lease_ttl: database::queries::ci_runs::LeaseTtl,
    lane: database::queries::ci_runs::LeaseRequestLane,
) -> Result<LeaseAssignmentOutcome, crate::ci_projects::SecretError> {
    let secret_limit = std::num::NonZeroU16::new(crate::ci_projects::SECRETS_PER_PROJECT_MAX)
        .unwrap_or_else(|| unreachable!());
    let assignment = pool
        .write(async move |connection| {
            let (leased, replaced) = database::queries::ci_runs::lease_with_replacements(
                connection, worker_id, lease_ttl, lane,
            )
            .await?;
            let mut concluded_run_ids = Vec::new();
            for step in replaced {
                let reports: Vec<_> = std::iter::once(step.job_id)
                    .chain(step.cascaded.iter().map(|job| job.job_id))
                    .map(|id| (id, crate::github::CheckRunStage::Completed))
                    .collect();
                crate::github::enqueue_check_run_reports(connection, &reports).await?;
                let stage = if step.run.lifecycle.is_terminal() {
                    concluded_run_ids.push(step.run.id);
                    crate::github::CheckRunStage::Completed
                } else {
                    crate::github::CheckRunStage::InProgress
                };
                crate::github::enqueue_run_check_run_report(connection, step.run.id, stage).await?;
            }
            crate::notifications::enqueue_runs_notifications(connection, &concluded_run_ids)
                .await?;
            let outcome = match leased {
                database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => {
                    let has_check_run = leased.run.github_check_run_id.is_some();
                    let starts_check_run = leased.run_started
                        && crate::github::is_github_triggered(leased.run.trigger.event());
                    if starts_check_run
                        || (has_check_run && (leased.run_started || leased.job.is_deploy()))
                    {
                        crate::github::enqueue_run_check_run_report(
                            connection,
                            leased.run.id,
                            crate::github::CheckRunStage::InProgress,
                        )
                        .await?;
                    }
                    let project = Box::new(
                        database::queries::ci_projects::get_project(
                            connection,
                            leased.run.project_id,
                        )
                        .await?,
                    );
                    let declared = leased.job.declared_secrets();
                    let secrets = if declared.is_empty() {
                        Vec::new()
                    } else if let Some(deploy_ref) =
                        database::types::ci::DeployRef::for_trigger_and_ref(
                            leased.run.trigger.event(),
                            &leased.run.ref_name,
                        )
                    {
                        let mut stored =
                            database::queries::ci_projects::list_project_secrets_for_deploy_ref(
                                connection,
                                leased.run.project_id,
                                &deploy_ref,
                                secret_limit,
                            )
                            .await?;
                        stored.retain(|secret| declared.contains(&secret.meta.name.as_str()));
                        stored
                    } else {
                        Vec::new()
                    };
                    std::ops::ControlFlow::Continue((leased, project, secrets))
                },
                database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob => {
                    std::ops::ControlFlow::Break(LeaseAssignmentOutcome::NoEligibleJob)
                },
                database::queries::ci_runs::LeaseJobOutcome::WorkerNotEligible => {
                    std::ops::ControlFlow::Break(LeaseAssignmentOutcome::WorkerNotEligible)
                },
                database::queries::ci_runs::LeaseJobOutcome::AtCapacity => {
                    std::ops::ControlFlow::Break(LeaseAssignmentOutcome::AtCapacity)
                },
            };
            Ok(outcome)
        })
        .await?;
    let (leased, project, stored) = match assignment {
        std::ops::ControlFlow::Break(outcome) => return Ok(outcome),
        std::ops::ControlFlow::Continue(assignment) => assignment,
    };
    let span = tracing::Span::current();
    span.record("run_id", *leased.run.id);
    span.record("job_id", *leased.job.id);
    span.record("project", project.slug.as_str());
    let secrets = if stored.is_empty() {
        Vec::new()
    } else {
        let opened = crate::admins::off_the_workers(move || {
            crate::ci_projects::decrypt_secrets(&cipher, stored)
        })
        .await
        .map_err(|cancelled| crate::ci_projects::SecretError::OpenCancelled(cancelled.0))
        .and_then(|result| result.map_err(crate::ci_projects::SecretError::Open));
        match opened {
            Ok(secrets) => secrets,
            Err(error) => {
                if let Err(release_error) =
                    release_unstarted_lease(pool, worker_id, leased.job.id, leased.lease_id).await
                {
                    tracing::error!(%release_error, "failed to release lease after secret error");
                }
                return Err(error);
            },
        }
    };
    crate::metrics::record_job_queue_wait(crate::metrics::JobQueueWait {
        project_slug: &project.slug,
        check_name: &leased.job.name,
        worker_name: &leased.worker_name,
        queued_at: leased.queued_at,
        leased_at: leased.job.updated_at,
    });
    Ok(LeaseAssignmentOutcome::Assigned { leased, project, secrets })
}

pub async fn list_waiting_prepares(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
) -> Result<Vec<database::types::JobId>, database::Error> {
    pool.read(async move |connection| {
        database::queries::ci_runs::list_waiting_prepares(connection, worker_id).await
    })
    .await
}

#[must_use]
#[derive(Debug)]
pub enum FindPrepareOutcome {
    Found(Box<database::queries::ci_runs::JobCheckContext>),
    NotWaiting,
}

pub async fn find_waiting_prepare(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
) -> Result<FindPrepareOutcome, database::Error> {
    pool.read(async move |connection| {
        let waiting =
            database::queries::ci_runs::list_waiting_prepares(connection, worker_id).await?;
        if !waiting.contains(&job_id) {
            return Ok(FindPrepareOutcome::NotWaiting);
        }
        let found = database::queries::ci_runs::get_job_check_context(connection, job_id).await?;
        Ok(found.map_or(FindPrepareOutcome::NotWaiting, |found| {
            FindPrepareOutcome::Found(Box::new(found))
        }))
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reaped {
    pub offline_workers: usize,
    pub expired_leases: usize,
}

pub async fn reap_stale(pool: &database::Pool) -> Result<Reaped, database::Error> {
    let (reaped, expired_details, expired_ids, events, retried) = pool
        .write(async move |connection| {
            let offline_workers = database::queries::ci_workers::mark_stale_workers_offline(
                connection,
                database::queries::ci_workers::WORKER_OFFLINE_AFTER_DEFAULT,
                REAP_BATCH,
            )
            .await?;
            let expired =
                database::queries::ci_runs::expire_stale_leases_detailed(connection, REAP_BATCH)
                    .await?;
            let reports: Vec<(database::types::JobId, crate::github::CheckRunStage)> = expired
                .terminated
                .iter()
                .filter(|terminated| {
                    crate::github::is_github_triggered(terminated.trigger_event)
                        || terminated.github_check_run_id.is_some()
                })
                .map(|terminated| (terminated.job_id, crate::github::CheckRunStage::Completed))
                .collect();
            crate::github::enqueue_check_run_reports(connection, &reports).await?;
            let run_reports: Vec<(database::types::RunId, crate::github::CheckRunStage)> = expired
                .terminated_runs
                .iter()
                .filter(|terminated_run| {
                    crate::github::is_github_triggered(terminated_run.trigger_event)
                        || terminated_run.github_check_run_id.is_some()
                })
                .map(|terminated_run| {
                    (terminated_run.run_id, crate::github::CheckRunStage::Completed)
                })
                .collect();
            crate::github::enqueue_run_check_run_reports(connection, &run_reports).await?;
            let terminated_run_ids: Vec<database::types::RunId> = expired
                .terminated_runs
                .iter()
                .map(|terminated_run| terminated_run.run_id)
                .collect();
            crate::notifications::enqueue_runs_notifications(connection, &terminated_run_ids)
                .await?;
            let events =
                crate::metrics::resolve_terminated_events(connection, &expired.terminated).await?;
            let retried =
                crate::metrics::resolve_retried_events(connection, &expired.retried).await?;
            let expired_ids: Vec<(database::types::RunId, database::types::JobId)> = expired
                .terminated
                .iter()
                .map(|terminated| (terminated.run_id, terminated.job_id))
                .collect();
            let changed = expired
                .details
                .iter()
                .map(|detail| (detail.run_id, detail.job_name.clone()))
                .chain(
                    expired.terminated.iter().map(|ended| (ended.run_id, ended.job_name.clone())),
                );
            report_deploy_waits(connection, changed).await?;
            let expired_leases = expired.total();
            let reaped = Reaped { offline_workers, expired_leases };
            Ok((reaped, expired.details, expired_ids, events, retried))
        })
        .await?;
    assert!(expired_details.len() <= usize::from(REAP_BATCH.get()));
    assert_eq!(expired_ids.len(), events.len());
    for detail in &expired_details {
        if detail.expired_for > crate::metrics::OVERDUE_LEASE_AFTER.get() {
            tracing::warn!(
                run_id = *detail.run_id,
                job_id = *detail.job_id,
                overdue_seconds = detail.expired_for.as_secs(),
                "reaped job lease more than a minute past its expiry"
            );
        }
    }
    for (&(run_id, job_id), event) in expired_ids.iter().zip(&events) {
        tracing::warn!(
            run_id = *run_id,
            job_id = *job_id,
            project = &*event.project_slug,
            state = event.state.as_str(),
            "expired stale job lease"
        );
    }
    crate::metrics::record_terminal_events(&events);
    crate::metrics::record_terminal_events(&retried);
    Ok(reaped)
}

pub async fn refuse_steps_without_secrets(pool: &database::Pool) -> Result<usize, database::Error> {
    let (refused, events) = pool
        .write(async move |connection| {
            let refusals =
                database::queries::ci_runs::refuse_steps_without_secrets(connection, REAP_BATCH)
                    .await?;
            let reports: Vec<_> = refusals
                .terminated
                .iter()
                .filter(|ended| {
                    crate::github::is_github_triggered(ended.trigger_event)
                        || ended.github_check_run_id.is_some()
                })
                .map(|ended| (ended.job_id, crate::github::CheckRunStage::Completed))
                .collect();
            crate::github::enqueue_check_run_reports(connection, &reports).await?;
            let run_reports: Vec<_> = refusals
                .runs
                .iter()
                .filter(|run| {
                    crate::github::is_github_triggered(run.trigger.event())
                        || run.github_check_run_id.is_some()
                })
                .map(|run| {
                    let stage = if run.lifecycle.is_terminal() {
                        crate::github::CheckRunStage::Completed
                    } else {
                        crate::github::CheckRunStage::InProgress
                    };
                    (run.id, stage)
                })
                .collect();
            crate::github::enqueue_run_check_run_reports(connection, &run_reports).await?;
            let finished_runs: Vec<_> = refusals
                .runs
                .iter()
                .filter(|run| run.lifecycle.is_terminal())
                .map(|run| run.id)
                .collect();
            crate::notifications::enqueue_runs_notifications(connection, &finished_runs).await?;
            let changed =
                refusals.terminated.iter().map(|ended| (ended.run_id, ended.job_name.clone()));
            report_deploy_waits(connection, changed).await?;
            let events =
                crate::metrics::resolve_terminated_events(connection, &refusals.terminated).await?;
            Ok((refusals.refused, events))
        })
        .await?;
    for &(run_id, job_id) in &refused {
        tracing::warn!(
            run_id = *run_id,
            job_id = *job_id,
            "failed a step whose run may not receive the secrets it declares"
        );
    }
    crate::metrics::record_terminal_events(&events);
    Ok(refused.len())
}

pub async fn renew_lease(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    lease_ttl: database::queries::ci_runs::LeaseTtl,
    mark_running: bool,
) -> Result<database::queries::ci_runs::RenewLeaseOutcome, database::Error> {
    let (outcome, project_slug) = pool
        .write(async move |connection| {
            let outcome = database::queries::ci_runs::renew_lease(
                connection,
                worker_id,
                job_id,
                lease_id,
                lease_ttl,
                mark_running,
            )
            .await?;
            let project_slug = if let database::queries::ci_runs::RenewLeaseOutcome::Renewed {
                ref job,
                started: Some(trigger_event),
                ..
            } = outcome
            {
                if crate::github::is_github_triggered(trigger_event)
                    || job.github_check_run_id.is_some()
                {
                    crate::github::enqueue_check_run_report(
                        connection,
                        job.id,
                        crate::github::CheckRunStage::InProgress,
                    )
                    .await?;
                }
                database::queries::metrics::get_project_slugs_by_run_ids(connection, &[job.run_id])
                    .await?
                    .remove(&job.run_id)
            } else {
                None
            };
            Ok((outcome, project_slug))
        })
        .await?;
    if let database::queries::ci_runs::RenewLeaseOutcome::Renewed { ref job, .. } = outcome {
        let span = tracing::Span::current();
        span.record("run_id", *job.run_id);
        if let Some(slug) = project_slug {
            span.record("project", &*slug);
        }
    }
    Ok(outcome)
}

pub async fn report_eval_jobs(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    eval_job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    head_tree: Option<&database::types::GitTree>,
    new_jobs: &[database::queries::ci_runs::NewJobSpec],
) -> Result<database::queries::ci_runs::ReportEvalJobsOutcome, database::Error> {
    report_eval_jobs_with_concurrency(
        pool,
        worker_id,
        eval_job_id,
        lease_id,
        head_tree,
        new_jobs,
        None,
    )
    .await
}

pub async fn report_eval_jobs_with_concurrency(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    eval_job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    head_tree: Option<&database::types::GitTree>,
    new_jobs: &[database::queries::ci_runs::NewJobSpec],
    run_concurrency: Option<database::queries::ci_runs::ConcurrencyPolicy>,
) -> Result<database::queries::ci_runs::ReportEvalJobsOutcome, database::Error> {
    let new_jobs = new_jobs.to_vec();
    let head_tree = head_tree.cloned();
    let (outcome, project_slug, terminal_events) = pool
        .write(async move |connection| {
            let outcome = database::queries::ci_runs::report_eval_jobs_with_concurrency(
                connection,
                worker_id,
                eval_job_id,
                lease_id,
                head_tree.as_ref(),
                &new_jobs,
                run_concurrency.as_ref(),
            )
            .await?;
            let mut events = Vec::new();
            let inserted = match &outcome {
                database::queries::ci_runs::ReportEvalJobsOutcome::Inserted {
                    jobs,
                    run,
                    superseded_runs,
                    cancelled_group_jobs,
                } => Some((jobs, run, superseded_runs, cancelled_group_jobs)),
                _ => None,
            };
            if let Some((jobs, run, superseded_runs, cancelled_group_jobs)) = inserted {
                if crate::github::is_github_triggered(run.trigger.event())
                    || run.github_check_run_id.is_some()
                {
                    let reports: Vec<(database::types::JobId, crate::github::CheckRunStage)> = jobs
                        .iter()
                        .map(|job| {
                            let stage = if job.lifecycle.is_terminal() {
                                crate::github::CheckRunStage::Completed
                            } else {
                                crate::github::CheckRunStage::Queued
                            };
                            (job.id, stage)
                        })
                        .collect();
                    crate::github::enqueue_check_run_reports(connection, &reports).await?;
                    report_deploy_waits(
                        connection,
                        jobs.iter().map(|job| (run.id, job.name.clone())),
                    )
                    .await?;
                }
                for superseded in superseded_runs {
                    let cancelled_events = conclude_cancelled_run(
                        connection,
                        &superseded.run,
                        &superseded.newly_cancelled,
                    )
                    .await?;
                    events.extend(cancelled_events);
                }
                if !cancelled_group_jobs.is_empty() {
                    let reports: Vec<(database::types::JobId, crate::github::CheckRunStage)> =
                        cancelled_group_jobs
                            .iter()
                            .filter(|job| {
                                crate::github::is_github_triggered(job.trigger_event)
                                    || job.github_check_run_id.is_some()
                            })
                            .map(|job| (job.job_id, crate::github::CheckRunStage::Completed))
                            .collect();
                    crate::github::enqueue_check_run_reports(connection, &reports).await?;
                    let lookups: Vec<crate::metrics::TerminalJobLookup> = cancelled_group_jobs
                        .iter()
                        .map(|job| crate::metrics::TerminalJobLookup {
                            check_name: job.job_name.clone(),
                            state: job.state,
                            failure_cause: job.failure_cause,
                            retried: None,
                            worker: job.worker,
                            finished_at: job.finished_at,
                        })
                        .collect();
                    let job_events = crate::metrics::resolve_project_terminal_events(
                        connection,
                        run.project_id,
                        &lookups,
                    )
                    .await?;
                    events.extend(job_events);
                }
            }
            let project_slug = if let Some((_, run, _, _)) = inserted {
                Some(
                    database::queries::metrics::get_project_slug(connection, run.project_id)
                        .await?,
                )
            } else {
                None
            };
            Ok((outcome, project_slug, events))
        })
        .await?;
    if let database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { ref run, .. } = outcome {
        let span = tracing::Span::current();
        span.record("run_id", *run.id);
        if let Some(slug) = project_slug {
            span.record("project", &*slug);
        }
    }
    crate::metrics::record_terminal_events(&terminal_events);
    Ok(outcome)
}

pub async fn complete_job(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    completion: &database::queries::ci_runs::JobCompletion,
    worker_stats: Option<&crate::metrics::WorkerJobStats>,
    root_flake_has_x86_64_linux_checks: Option<bool>,
) -> Result<database::queries::ci_runs::CompleteJobOutcome, database::Error> {
    complete_job_with_summary(
        pool,
        worker_id,
        job_id,
        lease_id,
        completion,
        None,
        worker_stats,
        root_flake_has_x86_64_linux_checks,
    )
    .await
}

#[expect(
    clippy::too_many_arguments,
    reason = "mirrors complete_job with an optional structured summary_json payload"
)]
pub async fn complete_job_with_summary(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    completion: &database::queries::ci_runs::JobCompletion,
    summary_json: Option<&serde_json::Value>,
    worker_stats: Option<&crate::metrics::WorkerJobStats>,
    root_flake_has_x86_64_linux_checks: Option<bool>,
) -> Result<database::queries::ci_runs::CompleteJobOutcome, database::Error> {
    let completion = completion.clone();
    let summary_json = summary_json.cloned();
    let resource_report = worker_stats.map(|stats| {
        let from_cache =
            stats.nix_builds.is_some_and(|counts| counts.built() == 0 && counts.cached() > 0);
        database::queries::ci_runs::JobAttemptResourceReport {
            usage: stats.resources.unwrap_or_default(),
            from_cache,
        }
    });
    let reading = crate::failures::read_completion(pool, job_id, &completion).await?;
    let (outcome, completed_metrics, retried_events) = pool
        .write(async move |connection| {
            let outcome = database::queries::ci_runs::complete_job_with_summary(
                connection,
                worker_id,
                job_id,
                lease_id,
                &completion,
                reading.as_ref(),
                summary_json.as_ref(),
                root_flake_has_x86_64_linux_checks,
                resource_report.as_ref(),
            )
            .await?;
            let mut completed_metrics = None;
            let mut retried_events = Vec::new();
            if let database::queries::ci_runs::CompleteJobOutcome::Requeued {
                ref job,
                ref retried,
                ..
            } = outcome
            {
                report_deploy_waits(connection, [(job.run_id, job.name.clone())]).await?;
                retried_events = crate::metrics::resolve_retried_events(
                    connection,
                    std::slice::from_ref(&**retried),
                )
                .await?;
            }
            if let database::queries::ci_runs::CompleteJobOutcome::Completed {
                ref job,
                ref run,
                ref cascaded,
            } = outcome
            {
                let github_triggered = crate::github::is_github_triggered(run.trigger.event());
                let mut reports = Vec::with_capacity(1 + cascaded.len());
                if github_triggered || job.github_check_run_id.is_some() {
                    reports.push((job.id, crate::github::CheckRunStage::Completed));
                }
                for cancelled in cascaded {
                    if github_triggered || cancelled.github_check_run_id.is_some() {
                        reports.push((cancelled.job_id, crate::github::CheckRunStage::Completed));
                    }
                }
                crate::github::enqueue_check_run_reports(connection, &reports).await?;
                if run.lifecycle.is_terminal() {
                    if github_triggered || run.github_check_run_id.is_some() {
                        crate::github::enqueue_run_check_run_report(
                            connection,
                            run.id,
                            crate::github::CheckRunStage::Completed,
                        )
                        .await?;
                    }
                    crate::machine_minutes::enqueue_for_finished_run(connection, run).await?;
                    crate::notifications::enqueue_run_notifications(
                        connection,
                        run.id,
                        run.project_id,
                    )
                    .await?;
                } else {
                    let changed = cascaded.iter().map(|ended| ended.job_name.clone());
                    let changed = changed.chain([job.name.clone()]);
                    report_deploy_waits(connection, changed.map(|name| (run.id, name))).await?;
                }
                let (state, worker, finished_at) = match job.lifecycle {
                    database::queries::ci_runs::JobLifecycle::Succeeded {
                        worker_id,
                        started_at,
                        finished_at,
                        ..
                    } => (
                        database::types::TerminalJobState::Succeeded,
                        Some(database::queries::ci_runs::TerminatedJobWorker {
                            worker_id,
                            started_at: Some(started_at),
                        }),
                        finished_at,
                    ),
                    database::queries::ci_runs::JobLifecycle::Failed {
                        worker_id,
                        started_at,
                        finished_at,
                        ..
                    } => (
                        database::types::TerminalJobState::Failed,
                        Some(database::queries::ci_runs::TerminatedJobWorker {
                            worker_id,
                            started_at,
                        }),
                        finished_at,
                    ),
                    database::queries::ci_runs::JobLifecycle::Cancelled {
                        leased_by,
                        started_at,
                        finished_at,
                        ..
                    } => {
                        let worker = leased_by.map(|(worker_id, _)| {
                            database::queries::ci_runs::TerminatedJobWorker {
                                worker_id,
                                started_at,
                            }
                        });
                        if started_at.is_some() {
                            assert!(worker.is_some(), "started job must have a worker_id");
                        }
                        (database::types::TerminalJobState::Cancelled, worker, finished_at)
                    },
                    database::queries::ci_runs::JobLifecycle::TimedOut {
                        worker_id,
                        started_at,
                        finished_at,
                        ..
                    } => (
                        database::types::TerminalJobState::TimedOut,
                        Some(database::queries::ci_runs::TerminatedJobWorker {
                            worker_id,
                            started_at,
                        }),
                        finished_at,
                    ),
                    database::queries::ci_runs::JobLifecycle::WorkerLost {
                        worker_id,
                        started_at,
                        finished_at,
                        ..
                    } => (
                        database::types::TerminalJobState::WorkerLost,
                        Some(database::queries::ci_runs::TerminatedJobWorker {
                            worker_id,
                            started_at,
                        }),
                        finished_at,
                    ),
                    database::queries::ci_runs::JobLifecycle::Crashed {
                        worker_id,
                        started_at,
                        finished_at,
                        ..
                    } => (
                        database::types::TerminalJobState::Crashed,
                        Some(database::queries::ci_runs::TerminatedJobWorker {
                            worker_id,
                            started_at: Some(started_at),
                        }),
                        finished_at,
                    ),
                    database::queries::ci_runs::JobLifecycle::Incomplete {
                        worker_id,
                        started_at,
                        finished_at,
                        ..
                    } => (
                        database::types::TerminalJobState::Incomplete,
                        Some(database::queries::ci_runs::TerminatedJobWorker {
                            worker_id,
                            started_at: Some(started_at),
                        }),
                        finished_at,
                    ),
                    database::queries::ci_runs::JobLifecycle::Preempted {
                        worker_id,
                        started_at,
                        finished_at,
                        ..
                    } => (
                        database::types::TerminalJobState::Preempted,
                        Some(database::queries::ci_runs::TerminatedJobWorker {
                            worker_id,
                            started_at,
                        }),
                        finished_at,
                    ),
                    database::queries::ci_runs::JobLifecycle::Refused { .. }
                    | database::queries::ci_runs::JobLifecycle::Reused { .. }
                    | database::queries::ci_runs::JobLifecycle::Skipped { .. }
                    | database::queries::ci_runs::JobLifecycle::Queued { .. }
                    | database::queries::ci_runs::JobLifecycle::Leased { .. }
                    | database::queries::ci_runs::JobLifecycle::Running { .. }
                    | database::queries::ci_runs::JobLifecycle::Stopping { .. } => {
                        unreachable!("complete_job returns a job finished by a worker")
                    },
                };
                let mut lookups = Vec::with_capacity(1 + cascaded.len());
                lookups.push(crate::metrics::TerminalJobLookup {
                    check_name: job.name.clone(),
                    state,
                    failure_cause: job.failure_cause,
                    retried: None,
                    worker,
                    finished_at,
                });
                for cancelled in cascaded {
                    lookups.push(crate::metrics::TerminalJobLookup {
                        check_name: cancelled.job_name.clone(),
                        state: cancelled.state,
                        failure_cause: cancelled.failure_cause,
                        retried: None,
                        worker: cancelled.worker,
                        finished_at: cancelled.finished_at,
                    });
                }
                completed_metrics = Some(
                    crate::metrics::resolve_completed_job_metrics(
                        connection,
                        run.project_id,
                        worker_id,
                        &lookups,
                    )
                    .await?,
                );
            }
            Ok((outcome, completed_metrics, retried_events))
        })
        .await?;
    if let database::queries::ci_runs::CompleteJobOutcome::Completed { ref job, .. }
    | database::queries::ci_runs::CompleteJobOutcome::Requeued { ref job, .. } = outcome
        && job.kind.is_batch()
    {
        clear_blocked_ci_slots_after_batch(pool, worker_id).await;
    }
    crate::metrics::record_terminal_events(&retried_events);
    if let database::queries::ci_runs::CompleteJobOutcome::Requeued {
        ref job, ref retried, ..
    } = outcome
    {
        tracing::info!(
            run_id = *job.run_id,
            job_id = *job.id,
            attempt = *job.attempt,
            cause = retried.cause.as_str(),
            retry = retried.kind.as_str(),
            "retried failed job"
        );
    }
    if let Some((events, worker_target)) = completed_metrics {
        if let database::queries::ci_runs::CompleteJobOutcome::Completed {
            ref job, ref run, ..
        } = outcome
        {
            let span = tracing::Span::current();
            span.record("run_id", *run.id);
            span.record("job_id", *job.id);
            span.record("project", &**worker_target.as_target().project_slug);
        }
        crate::metrics::record_terminal_events(&events);
        if let Some(worker_stats) = worker_stats {
            crate::metrics::record_worker_job_stats(worker_target.as_target(), worker_stats);
            if let Some(usage) = worker_stats.resources
                && let database::queries::ci_runs::CompleteJobOutcome::Completed { ref job, .. } =
                    outcome
            {
                crate::metrics::record_job_resource_usage(
                    crate::metrics::JobResourceMetricTarget {
                        project_slug: worker_target.as_target().project_slug,
                        job_kind: job.kind,
                        required_arch: job.required_arch,
                        worker_name: worker_target.as_target().worker_name,
                    },
                    &usage,
                );
            }
        }
    }
    Ok(outcome)
}

pub async fn report_run_flake_checks(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    root_flake_has_x86_64_linux_checks: bool,
) -> Result<database::queries::ci_runs::ReportRunFlakeChecksOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::ci_runs::report_run_flake_checks(
            connection,
            worker_id,
            job_id,
            lease_id,
            root_flake_has_x86_64_linux_checks,
        )
        .await
    })
    .await
}

async fn clear_blocked_ci_slots_after_batch(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
) {
    let cleared = pool
        .write(async move |connection| {
            database::queries::ci_workers::clear_blocked_ci_slots_if_no_active_batch(
                connection, worker_id,
            )
            .await
        })
        .await;
    if let Err(error) = cleared {
        tracing::warn!(
            worker_id = *worker_id,
            %error,
            "the worker's held CI slots weren't cleared after its batch job ended; \
             its next heartbeat reports them"
        );
    }
}

pub async fn release_lease(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    mode: database::queries::ci_runs::ReleaseLeaseMode,
    gate_release: Option<database::queries::ci_runs::GateReleaseInput>,
) -> Result<database::queries::ci_runs::ReleaseLeaseOutcome, database::Error> {
    let (outcome, project_slug, events) = pool
        .write(async move |connection| {
            let outcome = database::queries::ci_runs::release_lease_with_gate(
                connection,
                worker_id,
                job_id,
                lease_id,
                mode,
                gate_release.as_ref(),
            )
            .await?;
            let (project_slug, events) = match &outcome {
                database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job, run } => {
                    report_deploy_waits(connection, [(run.id, job.name.clone())]).await?;
                    let slug =
                        database::queries::metrics::get_project_slug(connection, run.project_id)
                            .await?;
                    (Some(slug), Vec::new())
                },
                database::queries::ci_runs::ReleaseLeaseOutcome::WorkerLost {
                    job,
                    run,
                    cascaded,
                } => {
                    let github_triggered = crate::github::is_github_triggered(run.trigger.event());
                    let mut reports = Vec::with_capacity(1 + cascaded.len());
                    if github_triggered || job.github_check_run_id.is_some() {
                        reports.push((job.id, crate::github::CheckRunStage::Completed));
                    }
                    for cancelled in cascaded {
                        if github_triggered || cancelled.github_check_run_id.is_some() {
                            reports
                                .push((cancelled.job_id, crate::github::CheckRunStage::Completed));
                        }
                    }
                    crate::github::enqueue_check_run_reports(connection, &reports).await?;
                    if run.lifecycle.is_terminal() {
                        if github_triggered || run.github_check_run_id.is_some() {
                            crate::github::enqueue_run_check_run_report(
                                connection,
                                run.id,
                                crate::github::CheckRunStage::Completed,
                            )
                            .await?;
                        }
                        crate::notifications::enqueue_run_notifications(
                            connection,
                            run.id,
                            run.project_id,
                        )
                        .await?;
                    } else {
                        let changed = cascaded.iter().map(|ended| ended.job_name.clone());
                        let changed = changed.chain([job.name.clone()]);
                        report_deploy_waits(connection, changed.map(|name| (run.id, name))).await?;
                    }
                    let database::queries::ci_runs::JobLifecycle::WorkerLost {
                        worker_id: lost_worker_id,
                        started_at,
                        finished_at,
                        ..
                    } = job.lifecycle
                    else {
                        unreachable!("WorkerLost release outcome holds WorkerLost lifecycle");
                    };
                    let mut lookups = Vec::with_capacity(1 + cascaded.len());
                    lookups.push(crate::metrics::TerminalJobLookup {
                        check_name: job.name.clone(),
                        state: database::types::TerminalJobState::WorkerLost,
                        failure_cause: job.failure_cause,
                        retried: None,
                        worker: Some(database::queries::ci_runs::TerminatedJobWorker {
                            worker_id: lost_worker_id,
                            started_at,
                        }),
                        finished_at,
                    });
                    for cancelled in cascaded {
                        lookups.push(crate::metrics::TerminalJobLookup {
                            check_name: cancelled.job_name.clone(),
                            state: cancelled.state,
                            failure_cause: cancelled.failure_cause,
                            retried: None,
                            worker: cancelled.worker,
                            finished_at: cancelled.finished_at,
                        });
                    }
                    let events = crate::metrics::resolve_project_terminal_events(
                        connection,
                        run.project_id,
                        &lookups,
                    )
                    .await?;
                    let slug = events.first().map(|event| event.project_slug.clone());
                    (slug, events)
                },
                database::queries::ci_runs::ReleaseLeaseOutcome::RefundUnsupported
                | database::queries::ci_runs::ReleaseLeaseOutcome::StaleLease => (None, Vec::new()),
            };
            Ok((outcome, project_slug, events))
        })
        .await?;
    if let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { ref job, .. }
    | database::queries::ci_runs::ReleaseLeaseOutcome::WorkerLost { ref job, .. } = outcome
        && job.kind.is_batch()
    {
        clear_blocked_ci_slots_after_batch(pool, worker_id).await;
    }
    if let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { ref run, .. }
    | database::queries::ci_runs::ReleaseLeaseOutcome::WorkerLost { ref run, .. } = outcome
    {
        let span = tracing::Span::current();
        span.record("run_id", *run.id);
        if let Some(slug) = project_slug {
            span.record("project", &*slug);
        }
    }
    crate::metrics::record_terminal_events(&events);
    Ok(outcome)
}

pub async fn release_unstarted_lease(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
) -> Result<database::queries::ci_runs::ReleaseUnstartedLeaseOutcome, database::Error> {
    let (outcome, events) = pool
        .write(async move |connection| {
            let outcome = database::queries::ci_runs::release_unstarted_lease(
                connection, worker_id, job_id, lease_id,
            )
            .await?;
            let events =
                if let database::queries::ci_runs::ReleaseUnstartedLeaseOutcome::WorkerLost {
                    ref terminated,
                    ref terminated_run,
                } = outcome
                {
                    let reports: Vec<(database::types::JobId, crate::github::CheckRunStage)> =
                        terminated
                            .iter()
                            .filter(|job| {
                                crate::github::is_github_triggered(job.trigger_event)
                                    || job.github_check_run_id.is_some()
                            })
                            .map(|job| (job.job_id, crate::github::CheckRunStage::Completed))
                            .collect();
                    crate::github::enqueue_check_run_reports(connection, &reports).await?;
                    if let Some(run_ref) = terminated_run {
                        if crate::github::is_github_triggered(run_ref.trigger_event)
                            || run_ref.github_check_run_id.is_some()
                        {
                            crate::github::enqueue_run_check_run_report(
                                connection,
                                run_ref.run_id,
                                crate::github::CheckRunStage::Completed,
                            )
                            .await?;
                        }
                        crate::notifications::enqueue_run_notifications(
                            connection,
                            run_ref.run_id,
                            run_ref.project_id,
                        )
                        .await?;
                    }
                    let changed =
                        terminated.iter().map(|ended| (ended.run_id, ended.job_name.clone()));
                    report_deploy_waits(connection, changed).await?;
                    crate::metrics::resolve_terminated_events(connection, terminated).await?
                } else {
                    Vec::new()
                };
            Ok((outcome, events))
        })
        .await?;
    crate::metrics::record_terminal_events(&events);
    Ok(outcome)
}

pub async fn append_log_chunks(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    chunks: &[database::queries::ci_runs::LogChunkInput],
) -> Result<database::queries::ci_runs::AppendLogChunksOutcome, database::Error> {
    let chunks = chunks.to_vec();
    pool.write(async move |connection| {
        database::queries::ci_runs::append_log_chunks(
            connection, worker_id, job_id, lease_id, &chunks,
        )
        .await
    })
    .await
}

#[must_use]
pub enum JobLookupOutcome {
    Exists,
    NotFound,
}

pub async fn check_job_exists(
    pool: &database::Pool,
    job_id: database::types::JobId,
) -> Result<JobLookupOutcome, database::Error> {
    let exists = pool
        .read(async move |connection| {
            database::queries::ci_runs::job_exists(connection, job_id).await
        })
        .await?;
    Ok(if exists { JobLookupOutcome::Exists } else { JobLookupOutcome::NotFound })
}

pub async fn read_log_chunks(
    pool: &database::Pool,
    job_id: database::types::JobId,
    after_seq: Option<database::types::NonNegativeBigint>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<database::queries::ci_runs::JobLogChunk>, database::Error> {
    pool.read(async move |connection| {
        database::queries::ci_runs::read_log_chunks(connection, job_id, after_seq, limit).await
    })
    .await
}

pub async fn upsert_run_annotations(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    inputs: Vec<database::queries::ci_runs::UpsertRunAnnotationInput>,
) -> Result<database::queries::ci_runs::UpsertRunAnnotationsOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::ci_runs::upsert_run_annotations(
            connection, worker_id, job_id, lease_id, &inputs,
        )
        .await
    })
    .await
}
