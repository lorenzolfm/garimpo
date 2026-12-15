#[derive(Debug, Clone)]
pub struct TriggerJobSpec {
    pub name: database::types::JobName,
    pub kind: database::types::JobKind,
    pub target_public_id: Option<database::types::Uuidv7>,
    pub depends_on: Vec<String>,
    pub required_arch: database::types::WorkerArch,
    pub required_labels: Vec<String>,
    pub spec_json: serde_json::Value,
    pub max_attempts: database::types::PositiveSmallint,
}

#[derive(Debug, Clone)]
pub struct TriggerRunRequest {
    pub project_public_id: database::types::Uuidv7,
    pub trigger_event: database::types::RunTriggerEvent,
    pub ref_name: database::types::GitRefName,
    pub head_sha: database::types::Commit,
    pub base_sha: Option<database::types::Commit>,
    pub pr_number: Option<database::types::PositiveInteger>,
    pub actor: database::types::GithubActor,
    pub jobs: Vec<TriggerJobSpec>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerRunOutcome {
    Created {
        project_public_id: database::types::Uuidv7,
        run: Box<database::queries::runs::RunRow>,
        jobs: Vec<database::queries::runs::JobRow>,
    },
    ProjectNotFound,
    ProjectDisabled,
    AppNotInstalled,
    TargetNotFound(database::types::Uuidv7),
    TargetDisabled(database::types::Uuidv7),
    TargetKindMismatch(database::types::Uuidv7),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelRunOutcome {
    Cancelled {
        project_public_id: database::types::Uuidv7,
        run: Box<database::queries::runs::RunRow>,
        jobs: Vec<database::queries::runs::JobRow>,
    },
    AlreadyTerminal(Box<database::queries::runs::RunRow>),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListRunsOutcome {
    Listed(Vec<(database::types::Uuidv7, database::queries::runs::RunRow)>),
    ProjectNotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetRunOutcome {
    Found {
        project_public_id: database::types::Uuidv7,
        run: Box<database::queries::runs::RunRow>,
        jobs: Vec<database::queries::runs::JobRow>,
        artifacts: Vec<database::queries::runs::JobArtifactRow>,
    },
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListArtifactsOutcome {
    Listed {
        jobs: Vec<database::queries::runs::JobRow>,
        artifacts: Vec<database::queries::runs::JobArtifactRow>,
    },
    RunNotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcknowledgeCrashOutcome {
    Acknowledged {
        job_public_id: database::types::Uuidv7,
        artifact: database::queries::runs::JobArtifactRow,
    },
    NotFound,
}

pub async fn trigger_run(
    pool: &database::Pool,
    request: TriggerRunRequest,
) -> Result<TriggerRunOutcome, database::Error> {
    assert!(!request.jobs.is_empty(), "trigger_run requires at least one job");
    assert!(
        request.jobs.len() <= usize::from(database::queries::runs::JOBS_PER_RUN_MAX),
        "trigger_run jobs exceed JOBS_PER_RUN_MAX",
    );
    let project_public_id = request.project_public_id;
    let (outcome, project_slug) = pool
        .write(async move |connection| {
            let Some(project) =
                database::queries::projects::get_by_public_id(connection, project_public_id)
                    .await?
            else {
                return Ok((TriggerRunOutcome::ProjectNotFound, None));
            };
            let project_slug = Some(project.slug.clone());
            if !project.enabled {
                return Ok((TriggerRunOutcome::ProjectDisabled, project_slug));
            }
            if project.installation_id.is_none() || project.github_repo_id.is_none() {
                return Ok((TriggerRunOutcome::AppNotInstalled, project_slug));
            }
            let targets =
                database::queries::projects::list_targets_for_project(connection, project.id)
                    .await?;

            let mut resolved_targets = Vec::with_capacity(request.jobs.len());
            for job in &request.jobs {
                let target_id = match job.target_public_id {
                    None => None,
                    Some(target_public_id) => {
                        let Some(found) =
                            targets.iter().find(|item| item.public_id == target_public_id)
                        else {
                            return Ok((
                                TriggerRunOutcome::TargetNotFound(target_public_id),
                                project_slug,
                            ));
                        };
                        if !found.enabled {
                            return Ok((
                                TriggerRunOutcome::TargetDisabled(target_public_id),
                                project_slug,
                            ));
                        }
                        if found.kind != job.kind {
                            return Ok((
                                TriggerRunOutcome::TargetKindMismatch(target_public_id),
                                project_slug,
                            ));
                        }
                        Some(found.id)
                    },
                };
                resolved_targets.push(target_id);
            }

            let new_run = database::queries::runs::NewRun {
                project_id: project.id,
                trigger_event: request.trigger_event,
                ref_name: request.ref_name.clone(),
                head_sha: request.head_sha,
                base_sha: request.base_sha,
                pr_number: request.pr_number,
                actor: request.actor.clone(),
            };
            let run = database::queries::runs::insert_run(connection, &new_run).await?;
            let new_jobs: Vec<database::queries::runs::NewJob> = request
                .jobs
                .iter()
                .zip(resolved_targets.iter().copied())
                .map(|(job, target_id)| database::queries::runs::NewJob {
                    run_id: run.id,
                    target_id,
                    name: job.name.clone(),
                    kind: job.kind,
                    depends_on: job.depends_on.clone(),
                    required_arch: job.required_arch,
                    required_labels: job.required_labels.clone(),
                    spec_json: job.spec_json.clone(),
                    max_attempts: job.max_attempts,
                })
                .collect();
            let jobs = database::queries::runs::insert_jobs(connection, &new_jobs).await?;
            Ok((
                TriggerRunOutcome::Created {
                    project_public_id: project.public_id,
                    run: Box::new(run),
                    jobs,
                },
                project_slug,
            ))
        })
        .await?;
    let span = tracing::Span::current();
    if let Some(slug) = project_slug {
        span.record("project", &*slug);
    }
    if let TriggerRunOutcome::Created { ref run, ref jobs, .. } = outcome {
        span.record("run_id", *run.id);
        if let Some(job) = jobs.first() {
            span.record("job_id", *job.id);
        }
    }
    Ok(outcome)
}

pub async fn cancel_run(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    reason: database::types::RunCancelReason,
) -> Result<CancelRunOutcome, database::Error> {
    let (outcome, project_slug, events) = pool
        .write(async move |connection| {
            match database::queries::runs::cancel_run(connection, public_id, reason).await? {
                database::queries::runs::CancelRunResult::Cancelled {
                    run,
                    jobs,
                    newly_cancelled,
                } => {
                    let project_public_id = database::queries::projects::get_public_id_by_id(
                        connection,
                        run.project_id,
                    )
                    .await?;
                    let lookups: Vec<crate::metrics::TerminalJobLookup> = newly_cancelled
                        .iter()
                        .map(|job| {
                            let Some(finished_at) = job.finished_at else {
                                unreachable!("cancelled job has finished_at");
                            };
                            let worker = job.worker_id.map(|worker_id| {
                                database::queries::ci_runs::TerminatedJobWorker {
                                    worker_id,
                                    started_at: job.started_at,
                                }
                            });
                            if job.started_at.is_some() {
                                assert!(worker.is_some(), "started job must have a worker_id");
                            }
                            crate::metrics::TerminalJobLookup {
                                check_name: job.name.clone(),
                                state: database::types::TerminalJobState::Cancelled,
                                worker,
                                finished_at,
                            }
                        })
                        .collect();
                    let events = crate::metrics::resolve_project_terminal_events(
                        connection,
                        run.project_id,
                        &lookups,
                    )
                    .await?;
                    let project_slug = if let Some(first) = events.first() {
                        first.project_slug.clone()
                    } else {
                        database::queries::metrics::get_project_slug(connection, run.project_id)
                            .await?
                    };
                    Ok((
                        CancelRunOutcome::Cancelled { project_public_id, run, jobs },
                        Some(project_slug),
                        events,
                    ))
                },
                database::queries::runs::CancelRunResult::AlreadyTerminal(run) => {
                    let project_slug =
                        database::queries::metrics::get_project_slug(connection, run.project_id)
                            .await?;
                    Ok((CancelRunOutcome::AlreadyTerminal(run), Some(project_slug), Vec::new()))
                },
                database::queries::runs::CancelRunResult::NotFound => {
                    Ok((CancelRunOutcome::NotFound, None, Vec::new()))
                },
            }
        })
        .await?;
    let span = tracing::Span::current();
    match outcome {
        CancelRunOutcome::Cancelled { ref run, .. }
        | CancelRunOutcome::AlreadyTerminal(ref run) => {
            span.record("run_id", *run.id);
        },
        CancelRunOutcome::NotFound => {},
    }
    if let Some(slug) = project_slug {
        span.record("project", &*slug);
    }
    crate::metrics::record_terminal_events(&events);
    Ok(outcome)
}

pub async fn list_runs(
    pool: &database::Pool,
    project_public_id: Option<database::types::Uuidv7>,
    state: Option<database::types::RunState>,
    limit: std::num::NonZeroU16,
) -> Result<ListRunsOutcome, database::Error> {
    pool.read(async move |connection| {
        let filter_project = match project_public_id {
            None => None,
            Some(public_id) => {
                let Some(project) =
                    database::queries::projects::get_by_public_id(connection, public_id).await?
                else {
                    return Ok(ListRunsOutcome::ProjectNotFound);
                };
                Some(project)
            },
        };
        let runs = database::queries::runs::list_runs(
            connection,
            filter_project.as_ref().map(|item| item.id),
            state,
            limit,
        )
        .await?;
        let project_public_ids: std::collections::BTreeMap<
            database::types::ProjectId,
            database::types::Uuidv7,
        > = if let Some(project) = &filter_project {
            std::collections::BTreeMap::from([(project.id, project.public_id)])
        } else {
            let unique_ids: Vec<database::types::ProjectId> = runs
                .iter()
                .map(|run| run.project_id)
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            database::queries::projects::get_public_ids_by_ids(connection, &unique_ids)
                .await?
                .into_iter()
                .map(|row| (row.id, row.public_id))
                .collect()
        };
        let mut listed = Vec::with_capacity(runs.len());
        for run in runs {
            let Some(&project_pid) = project_public_ids.get(&run.project_id) else {
                unreachable!("runs.project_id references an existing project");
            };
            listed.push((project_pid, run));
        }
        Ok(ListRunsOutcome::Listed(listed))
    })
    .await
}

pub async fn get_run(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
) -> Result<GetRunOutcome, database::Error> {
    let (outcome, project_slug) = pool
        .read(async move |connection| {
            let Some(run) =
                database::queries::runs::get_run_by_public_id(connection, public_id).await?
            else {
                return Ok((GetRunOutcome::NotFound, None));
            };
            let jobs = database::queries::runs::list_jobs_for_run(connection, run.id).await?;
            let artifacts =
                database::queries::runs::list_artifacts_for_run(connection, run.id, None, false)
                    .await?;
            let project_public_id =
                database::queries::projects::get_public_id_by_id(connection, run.project_id)
                    .await?;
            let project_slug =
                database::queries::metrics::get_project_slug(connection, run.project_id).await?;
            Ok((
                GetRunOutcome::Found { project_public_id, run: Box::new(run), jobs, artifacts },
                Some(project_slug),
            ))
        })
        .await?;
    if let GetRunOutcome::Found { ref run, .. } = outcome {
        let span = tracing::Span::current();
        span.record("run_id", *run.id);
        if let Some(slug) = project_slug {
            span.record("project", &*slug);
        }
    }
    Ok(outcome)
}

pub async fn list_artifacts(
    pool: &database::Pool,
    run_public_id: database::types::Uuidv7,
    kind: Option<database::types::ArtifactKind>,
    unacknowledged_only: bool,
) -> Result<ListArtifactsOutcome, database::Error> {
    let (outcome, span_fields) = pool
        .read(async move |connection| {
            let Some(run) =
                database::queries::runs::get_run_by_public_id(connection, run_public_id).await?
            else {
                return Ok((ListArtifactsOutcome::RunNotFound, None));
            };
            let project_slug =
                database::queries::metrics::get_project_slug(connection, run.project_id).await?;
            let jobs = database::queries::runs::list_jobs_for_run(connection, run.id).await?;
            let artifacts = database::queries::runs::list_artifacts_for_run(
                connection,
                run.id,
                kind,
                unacknowledged_only,
            )
            .await?;
            Ok((ListArtifactsOutcome::Listed { jobs, artifacts }, Some((run.id, project_slug))))
        })
        .await?;
    if let Some((run_id, project_slug)) = span_fields {
        let span = tracing::Span::current();
        span.record("run_id", *run_id);
        span.record("project", &*project_slug);
    }
    Ok(outcome)
}

pub async fn acknowledge_crash(
    pool: &database::Pool,
    artifact_public_id: database::types::Uuidv7,
) -> Result<AcknowledgeCrashOutcome, database::Error> {
    let outcome = pool
        .write(async move |connection| {
            let Some(artifact) =
                database::queries::runs::acknowledge_crash(connection, artifact_public_id).await?
            else {
                return Ok(AcknowledgeCrashOutcome::NotFound);
            };
            let job_public_id =
                database::queries::runs::get_job_public_id(connection, artifact.job_id).await?;
            Ok(AcknowledgeCrashOutcome::Acknowledged { job_public_id, artifact })
        })
        .await?;
    if let AcknowledgeCrashOutcome::Acknowledged { ref artifact, .. } = outcome {
        tracing::Span::current().record("job_id", *artifact.job_id);
    }
    Ok(outcome)
}

pub async fn record_artifact(
    pool: &database::Pool,
    input: database::queries::runs::NewJobArtifact,
) -> Result<database::queries::runs::JobArtifactRow, database::Error> {
    pool.write(async move |connection| {
        database::queries::runs::insert_job_artifact(connection, &input).await
    })
    .await
}
