pub const LIST_LIMIT_DEFAULT: u16 = 50;
pub const LIST_LIMIT_MAX: u16 = 250;
const REAP_BATCH: std::num::NonZeroU16 = std::num::NonZeroU16::new(32).unwrap();

pub async fn trigger_run(
    pool: &database::Pool,
    input: &database::queries::ci_runs::CreateRunInput,
) -> Result<database::queries::ci_runs::CreateRunOutcome, database::Error> {
    let input = input.clone();
    pool.write(async move |connection| {
        database::queries::ci_runs::create_run(connection, &input).await
    })
    .await
}

#[must_use]
pub enum GetRunOutcome {
    Found(Box<database::queries::ci_runs::RunWithJobs>),
    NotFound,
}

pub async fn get_run(
    pool: &database::Pool,
    run_id: database::types::RunId,
) -> Result<GetRunOutcome, database::Error> {
    let found = pool
        .read(async move |connection| database::queries::ci_runs::get_run(connection, run_id).await)
        .await?;
    Ok(match found {
        Some(run) => GetRunOutcome::Found(Box::new(run)),
        None => GetRunOutcome::NotFound,
    })
}

pub async fn list_runs(
    pool: &database::Pool,
    project_id: Option<database::types::ProjectId>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<database::queries::ci_runs::RunRecord>, database::Error> {
    pool.read(async move |connection| {
        database::queries::ci_runs::list_runs(connection, project_id, limit).await
    })
    .await
}

pub async fn cancel_run(
    pool: &database::Pool,
    run_id: database::types::RunId,
    reason: database::types::ci::RunCancelReason,
) -> Result<database::queries::ci_runs::CancelRunOutcome, database::Error> {
    pool.write(async move |connection| {
        let outcome = database::queries::ci_runs::cancel_run(connection, run_id, reason).await?;
        if let database::queries::ci_runs::CancelRunOutcome::Cancelled(ref run_with_jobs) = outcome
        {
            let github_triggered =
                crate::github::is_github_triggered(run_with_jobs.run.trigger.event());
            for job in &run_with_jobs.jobs {
                if matches!(
                    job.lifecycle,
                    database::queries::ci_runs::JobLifecycle::Cancelled { .. }
                ) && (github_triggered || job.github_check_run_id.is_some())
                {
                    crate::github::enqueue_check_run_report(
                        connection,
                        job.id,
                        crate::github::CheckRunStage::Completed,
                    )
                    .await?;
                }
            }
        }
        Ok(outcome)
    })
    .await
}

pub async fn rerun_job(
    pool: &database::Pool,
    job_id: database::types::JobId,
) -> Result<database::queries::ci_runs::RerunJobOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::ci_runs::rerun_job(connection, job_id).await
    })
    .await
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

pub async fn lease_job(
    pool: &database::Pool,
    cipher: std::sync::Arc<seal::Cipher>,
    worker_id: database::types::WorkerId,
    lease_ttl: database::queries::ci_runs::LeaseTtl,
) -> Result<LeaseAssignmentOutcome, crate::ci_projects::SecretError> {
    let (offline_workers, expired_leases) = pool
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
            for terminated in &expired.terminated {
                if crate::github::is_github_triggered(terminated.trigger_event)
                    || terminated.github_check_run_id.is_some()
                {
                    crate::github::enqueue_check_run_report(
                        connection,
                        terminated.job_id,
                        crate::github::CheckRunStage::Completed,
                    )
                    .await?;
                }
            }
            Ok((offline_workers, expired.total))
        })
        .await?;
    if offline_workers > 0 || expired_leases > 0 {
        tracing::debug!(offline_workers, expired_leases, "reaped stale workers and leases");
    }

    let secret_limit = std::num::NonZeroU16::new(crate::ci_projects::SECRETS_PER_PROJECT_MAX)
        .unwrap_or_else(|| unreachable!());
    let open_error: std::sync::Arc<std::sync::Mutex<Option<seal::OpenError>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    let open_error_write = std::sync::Arc::clone(&open_error);
    let written = pool
        .write(async move |connection| {
            let leased =
                database::queries::ci_runs::lease_next_job(connection, worker_id, lease_ttl)
                    .await?;
            let outcome = match leased {
                database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => {
                    let project = Box::new(
                        database::queries::ci_projects::get_project(
                            connection,
                            leased.run.project_id,
                        )
                        .await?,
                    );
                    let secrets = if let Some(deploy_ref) =
                        database::types::ci::DeployRef::for_trigger_and_ref(
                            leased.run.trigger.event(),
                            &leased.run.ref_name,
                        ) {
                        let stored =
                            database::queries::ci_projects::list_project_secrets_for_deploy_ref(
                                connection,
                                leased.run.project_id,
                                &deploy_ref,
                                secret_limit,
                            )
                            .await?;
                        match crate::ci_projects::decrypt_secrets(&cipher, stored) {
                            Ok(decrypted) => decrypted,
                            Err(error) => {
                                *open_error_write
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                                    Some(error);
                                return Err(
                                    database::queries::ci_projects::sealed_secret_open_error(
                                        format!("failed to decrypt project secret: {error}"),
                                    ),
                                );
                            },
                        }
                    } else {
                        Vec::new()
                    };
                    LeaseAssignmentOutcome::Assigned { leased, project, secrets }
                },
                database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob => {
                    LeaseAssignmentOutcome::NoEligibleJob
                },
                database::queries::ci_runs::LeaseJobOutcome::WorkerNotEligible => {
                    LeaseAssignmentOutcome::WorkerNotEligible
                },
                database::queries::ci_runs::LeaseJobOutcome::AtCapacity => {
                    LeaseAssignmentOutcome::AtCapacity
                },
            };
            Ok(outcome)
        })
        .await;
    match written {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            if let Some(open_err) =
                open_error.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
            {
                return Err(crate::ci_projects::SecretError::Open(open_err));
            }
            Err(crate::ci_projects::SecretError::Database(error))
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reaped {
    pub offline_workers: usize,
    pub expired_leases: usize,
}

pub async fn reap_stale(pool: &database::Pool) -> Result<Reaped, database::Error> {
    pool.write(async move |connection| {
        let offline_workers = database::queries::ci_workers::mark_stale_workers_offline(
            connection,
            database::queries::ci_workers::WORKER_OFFLINE_AFTER_DEFAULT,
            REAP_BATCH,
        )
        .await?;
        let expired_leases =
            database::queries::ci_runs::expire_stale_leases(connection, REAP_BATCH).await?;
        Ok(Reaped { offline_workers, expired_leases })
    })
    .await
}

pub async fn renew_lease(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    lease_ttl: database::queries::ci_runs::LeaseTtl,
    mark_running: bool,
) -> Result<database::queries::ci_runs::RenewLeaseOutcome, database::Error> {
    pool.write(async move |connection| {
        let outcome = database::queries::ci_runs::renew_lease(
            connection,
            worker_id,
            job_id,
            lease_id,
            lease_ttl,
            mark_running,
        )
        .await?;
        if let database::queries::ci_runs::RenewLeaseOutcome::Renewed {
            ref job,
            started: Some(trigger_event),
            ..
        } = outcome
            && (crate::github::is_github_triggered(trigger_event)
                || job.github_check_run_id.is_some())
        {
            crate::github::enqueue_check_run_report(
                connection,
                job.id,
                crate::github::CheckRunStage::InProgress,
            )
            .await?;
        }
        Ok(outcome)
    })
    .await
}

pub async fn report_eval_jobs(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    eval_job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    new_jobs: &[database::queries::ci_runs::NewJobSpec],
) -> Result<database::queries::ci_runs::ReportEvalJobsOutcome, database::Error> {
    let new_jobs = new_jobs.to_vec();
    pool.write(async move |connection| {
        database::queries::ci_runs::report_eval_jobs(
            connection,
            worker_id,
            eval_job_id,
            lease_id,
            &new_jobs,
        )
        .await
    })
    .await
}

pub async fn complete_job(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    completion: &database::queries::ci_runs::JobCompletion,
) -> Result<database::queries::ci_runs::CompleteJobOutcome, database::Error> {
    let completion = completion.clone();
    pool.write(async move |connection| {
        let outcome = database::queries::ci_runs::complete_job(
            connection,
            worker_id,
            job_id,
            lease_id,
            &completion,
        )
        .await?;
        if let database::queries::ci_runs::CompleteJobOutcome::Completed {
            ref job,
            ref run,
            ref cascaded,
        } = outcome
        {
            let github_triggered = crate::github::is_github_triggered(run.trigger.event());
            if github_triggered || job.github_check_run_id.is_some() {
                crate::github::enqueue_check_run_report(
                    connection,
                    job.id,
                    crate::github::CheckRunStage::Completed,
                )
                .await?;
            }
            for cancelled in cascaded {
                if github_triggered || cancelled.github_check_run_id.is_some() {
                    crate::github::enqueue_check_run_report(
                        connection,
                        cancelled.job_id,
                        crate::github::CheckRunStage::Completed,
                    )
                    .await?;
                }
            }
        }
        Ok(outcome)
    })
    .await
}

pub async fn release_unstarted_lease(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
) -> Result<database::queries::ci_runs::ReleaseUnstartedLeaseOutcome, database::Error> {
    pool.write(async move |connection| {
        let outcome = database::queries::ci_runs::release_unstarted_lease(
            connection, worker_id, job_id, lease_id,
        )
        .await?;
        if let database::queries::ci_runs::ReleaseUnstartedLeaseOutcome::WorkerLost {
            ref terminated,
        } = outcome
        {
            for job in terminated {
                if crate::github::is_github_triggered(job.trigger_event)
                    || job.github_check_run_id.is_some()
                {
                    crate::github::enqueue_check_run_report(
                        connection,
                        job.job_id,
                        crate::github::CheckRunStage::Completed,
                    )
                    .await?;
                }
            }
        }
        Ok(outcome)
    })
    .await
}

pub async fn append_log_chunk(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    stream: database::types::ci::JobLogStream,
    data: &database::types::ci::JobLogChunkData,
) -> Result<database::queries::ci_runs::AppendLogChunkOutcome, database::Error> {
    let data = data.clone();
    pool.write(async move |connection| {
        database::queries::ci_runs::append_log_chunk(
            connection, worker_id, job_id, lease_id, stream, &data,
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
