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
    TargetNotFound(database::types::Uuidv7),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelRunOutcome {
    Cancelled {
        project_public_id: database::types::Uuidv7,
        run: Box<database::queries::runs::RunRow>,
        jobs: Vec<database::queries::runs::JobRow>,
    },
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
    Acknowledged(database::queries::runs::JobArtifactRow),
    NotFound,
}

pub async fn trigger_run(
    pool: &database::Pool,
    request: TriggerRunRequest,
) -> Result<TriggerRunOutcome, database::Error> {
    let project_public_id = request.project_public_id;
    let project_row = pool
        .read(async move |connection| {
            let Some(project) =
                database::queries::projects::get_by_public_id(connection, project_public_id)
                    .await?
            else {
                return Ok(None);
            };
            let targets =
                database::queries::projects::list_targets_for_project(connection, project.id)
                    .await?;
            Ok(Some((project, targets)))
        })
        .await?;

    let Some((project, targets)) = project_row else {
        return Ok(TriggerRunOutcome::ProjectNotFound);
    };
    if !project.enabled {
        return Ok(TriggerRunOutcome::ProjectDisabled);
    }

    let mut resolved_targets = Vec::with_capacity(request.jobs.len());
    for job in &request.jobs {
        let target_id = match job.target_public_id {
            None => None,
            Some(target_public_id) => {
                let Some(found) = targets.iter().find(|item| item.public_id == target_public_id)
                else {
                    return Ok(TriggerRunOutcome::TargetNotFound(target_public_id));
                };
                Some(found.id)
            },
        };
        resolved_targets.push(target_id);
    }

    let project_id = project.id;
    let project_public_id = project.public_id;
    pool.write(async move |connection| {
        let new_run = database::queries::runs::NewRun {
            project_id,
            trigger_event: request.trigger_event,
            ref_name: request.ref_name.clone(),
            head_sha: request.head_sha,
            base_sha: request.base_sha,
            pr_number: request.pr_number,
            actor: request.actor.clone(),
        };
        let run = database::queries::runs::insert_run(connection, &new_run).await?;
        let mut jobs = Vec::with_capacity(request.jobs.len());
        for (job, target_id) in request.jobs.iter().zip(resolved_targets.iter().copied()) {
            let new_job = database::queries::runs::NewJob {
                run_id: run.id,
                target_id,
                name: job.name.clone(),
                kind: job.kind,
                depends_on: job.depends_on.clone(),
                required_arch: job.required_arch,
                required_labels: job.required_labels.clone(),
                spec_json: job.spec_json.clone(),
                max_attempts: job.max_attempts,
            };
            jobs.push(database::queries::runs::insert_job(connection, &new_job).await?);
        }
        Ok(TriggerRunOutcome::Created { project_public_id, run: Box::new(run), jobs })
    })
    .await
}

pub async fn cancel_run(
    pool: &database::Pool,
    public_id: database::types::Uuidv7,
    reason: database::types::RunCancelReason,
) -> Result<CancelRunOutcome, database::Error> {
    let cancelled = pool
        .write(async move |connection| {
            database::queries::runs::cancel_run(connection, public_id, reason).await
        })
        .await?;
    let Some((run, jobs)) = cancelled else {
        return Ok(CancelRunOutcome::NotFound);
    };
    let project_public_id = lookup_project_public_id(pool, run.project_id).await?;
    Ok(CancelRunOutcome::Cancelled { project_public_id, run: Box::new(run), jobs })
}

pub async fn list_runs(
    pool: &database::Pool,
    project_public_id: Option<database::types::Uuidv7>,
    state: Option<database::types::RunState>,
    limit: u16,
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
        let projects = database::queries::projects::list_projects(
            connection,
            true,
            None,
            database::queries::projects::LIST_LIMIT_MAX,
        )
        .await?;
        let mut listed = Vec::with_capacity(runs.len());
        for run in runs {
            let project_pid = filter_project
                .as_ref()
                .filter(|item| item.id == run.project_id)
                .map(|item| item.public_id)
                .or_else(|| {
                    projects
                        .iter()
                        .find(|item| item.id == run.project_id)
                        .map(|item| item.public_id)
                })
                .unwrap_or(run.public_id);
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
    pool.read(async move |connection| {
        let Some(run) =
            database::queries::runs::get_run_by_public_id(connection, public_id).await?
        else {
            return Ok(GetRunOutcome::NotFound);
        };
        let jobs = database::queries::runs::list_jobs_for_run(connection, run.id).await?;
        let artifacts =
            database::queries::runs::list_artifacts_for_run(connection, run.id, None, false)
                .await?;
        let projects = database::queries::projects::list_projects(
            connection,
            true,
            None,
            database::queries::projects::LIST_LIMIT_MAX,
        )
        .await?;
        let project_public_id = projects
            .iter()
            .find(|item| item.id == run.project_id)
            .map_or(run.public_id, |item| item.public_id);
        Ok(GetRunOutcome::Found { project_public_id, run: Box::new(run), jobs, artifacts })
    })
    .await
}

pub async fn list_artifacts(
    pool: &database::Pool,
    run_public_id: database::types::Uuidv7,
    kind: Option<database::types::ArtifactKind>,
    unacknowledged_only: bool,
) -> Result<ListArtifactsOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(run) =
            database::queries::runs::get_run_by_public_id(connection, run_public_id).await?
        else {
            return Ok(ListArtifactsOutcome::RunNotFound);
        };
        let jobs = database::queries::runs::list_jobs_for_run(connection, run.id).await?;
        let artifacts = database::queries::runs::list_artifacts_for_run(
            connection,
            run.id,
            kind,
            unacknowledged_only,
        )
        .await?;
        Ok(ListArtifactsOutcome::Listed { jobs, artifacts })
    })
    .await
}

pub async fn acknowledge_crash(
    pool: &database::Pool,
    artifact_public_id: database::types::Uuidv7,
) -> Result<AcknowledgeCrashOutcome, database::Error> {
    pool.write(async move |connection| {
        match database::queries::runs::acknowledge_crash(connection, artifact_public_id).await? {
            Some(artifact) => Ok(AcknowledgeCrashOutcome::Acknowledged(artifact)),
            None => Ok(AcknowledgeCrashOutcome::NotFound),
        }
    })
    .await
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

async fn lookup_project_public_id(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
) -> Result<database::types::Uuidv7, database::Error> {
    pool.read(async move |connection| {
        let projects = database::queries::projects::list_projects(
            connection,
            true,
            None,
            database::queries::projects::LIST_LIMIT_MAX,
        )
        .await?;
        let found = projects.iter().find(|item| item.id == project_id).map(|item| item.public_id);
        Ok(found.unwrap_or_else(|| database::types::Uuidv7::new(connection.now())))
    })
    .await
}
