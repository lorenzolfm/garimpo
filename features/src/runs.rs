use sha2::Digest as _;

pub const ARTIFACT_PAYLOAD_BYTES_MAX: usize = artifacts::report::CRASH_PAYLOAD_BYTES_MAX;
pub const MUTATION_ARTIFACT_PAYLOAD_BYTES_MAX: usize = artifacts::mutants::OUTCOMES_JSON_BYTES_MAX;
pub const ARTIFACT_CHUNK_BYTES_MAX: usize = 65_536;

const _: () = assert!(ARTIFACT_PAYLOAD_BYTES_MAX > 0);
const _: () =
    assert!(ARTIFACT_PAYLOAD_BYTES_MAX == database::queries::runs::ARTIFACT_PAYLOAD_BYTES_MAX);
const _: () = assert!(
    MUTATION_ARTIFACT_PAYLOAD_BYTES_MAX
        == database::queries::runs::MUTATION_ARTIFACT_PAYLOAD_BYTES_MAX
);
const _: () = assert!(ARTIFACT_CHUNK_BYTES_MAX > 0);

#[must_use]
pub const fn artifact_payload_bytes_max(kind: database::types::ArtifactKind) -> usize {
    database::queries::runs::artifact_payload_bytes_max(kind)
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadJobArtifactOutcome {
    Created(Box<database::queries::runs::JobArtifactRow>),
    AlreadyPresent(Box<database::queries::runs::JobArtifactRow>),
    StaleLease,
    Conflict,
    TooManyArtifacts,
    OutsideLeasedAttempt,
    PayloadTooLarge,
    SizeMismatch,
    DigestMismatch,
}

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
        wait_reasons: database::queries::ci_runs::JobWaitReasons,
        measured_sizes: database::queries::job_resources::JobMeasuredSizes,
        expected_sizes: database::queries::job_resources::JobExpectedSizes,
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

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetArtifactPayloadOutcome {
    Found {
        job_public_id: database::types::Uuidv7,
        artifact: Box<database::queries::runs::JobArtifactRow>,
        payload: Option<Vec<u8>>,
    },
    NotFound,
}

fn missing_or_null(object: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    object.get(key).is_none_or(serde_json::Value::is_null)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BatchSpecBudget {
    DefaultFromTarget,
    DeferredToLease,
}

pub(crate) fn enrich_batch_spec(
    base_spec: &serde_json::Value,
    target: &database::queries::projects::TargetRow,
    project: Option<&project_config::ProjectConfig>,
    budget: BatchSpecBudget,
) -> serde_json::Value {
    let Some(base_object) = base_spec.as_object() else {
        unreachable!("trigger_run validates spec_json as a JSON object");
    };
    let mut object = base_object.clone();
    object.insert("target".to_owned(), serde_json::Value::String((*target.name).to_owned()));
    object.insert("cpu_millicores".to_owned(), serde_json::json!(*target.cpu_millicores));
    object.insert("memory_mib".to_owned(), serde_json::json!(*target.memory_mib));
    if missing_or_null(&object, "image")
        && let Some(image) = target.image.as_ref()
    {
        object.insert("image".to_owned(), serde_json::Value::String((**image).to_owned()));
    }
    if budget == BatchSpecBudget::DefaultFromTarget
        && missing_or_null(&object, "duration_seconds")
        && missing_or_null(&object, "deadline_seconds")
    {
        object.insert(
            "duration_seconds".to_owned(),
            serde_json::json!(*target.default_duration_seconds),
        );
    }
    let Some(project) = project else {
        return serde_json::Value::Object(object);
    };
    if target.kind == database::types::JobKind::Mutation {
        if let Some(config) =
            project.mutation_targets().iter().find(|item| item.name() == &*target.name)
        {
            if missing_or_null(&object, "tool") {
                object.insert("tool".to_owned(), serde_json::json!(config.tool()));
            }
            if missing_or_null(&object, "package")
                && let Some(package) = config.package()
            {
                object.insert("package".to_owned(), serde_json::json!(package));
            }
            if missing_or_null(&object, "directory")
                && let Some(directory) = config.directory()
            {
                object.insert("directory".to_owned(), serde_json::json!(directory));
            }
            if missing_or_null(&object, "scope") && !config.scope().is_empty() {
                object.insert("scope".to_owned(), serde_json::json!(config.scope()));
            }
            if missing_or_null(&object, "ci_slot_weight")
                && let Some(weight) = config.ci_slot_weight()
            {
                object.insert("ci_slot_weight".to_owned(), serde_json::json!(weight));
            }
        }
    } else if let Some(config) =
        project.fuzz_targets().iter().find(|item| item.name() == &*target.name)
    {
        if missing_or_null(&object, "binary") && missing_or_null(&object, "command") {
            object
                .insert("binary".to_owned(), serde_json::Value::String(config.binary().to_owned()));
        }
        if missing_or_null(&object, "seed_corpus_dir")
            && let Some(seed_dir) = config.seed_corpus_dir()
        {
            object.insert(
                "seed_corpus_dir".to_owned(),
                serde_json::Value::String(seed_dir.to_owned()),
            );
        }
        if missing_or_null(&object, "dictionary")
            && let Some(dictionary) = config.dictionary()
        {
            object
                .insert("dictionary".to_owned(), serde_json::Value::String(dictionary.to_owned()));
        }
        if missing_or_null(&object, "max_len")
            && let Some(max_len) = config.max_len()
        {
            object.insert("max_len".to_owned(), serde_json::json!(max_len));
        }
        if missing_or_null(&object, "timeout_seconds")
            && let Some(timeout_seconds) = config.timeout_seconds()
        {
            object.insert("timeout_seconds".to_owned(), serde_json::json!(timeout_seconds));
        }
        if missing_or_null(&object, "stop_on_crash") {
            object.insert("stop_on_crash".to_owned(), serde_json::json!(config.stop_on_crash()));
        }
        if missing_or_null(&object, "ci_slot_weight")
            && let Some(weight) = config.ci_slot_weight()
        {
            object.insert("ci_slot_weight".to_owned(), serde_json::json!(weight));
        }
    }
    serde_json::Value::Object(object)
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
            let parsed_config = project
                .config_override_toml
                .as_ref()
                .or(project.synced_config_toml.as_ref())
                .and_then(|toml| match project_config::parse(toml) {
                    Ok(config) => Some(config),
                    Err(error) => {
                        tracing::warn!(
                            project = %*project.slug,
                            %error,
                            "stored project config failed to parse during trigger_run",
                        );
                        None
                    },
                });

            let mut resolved_targets = Vec::with_capacity(request.jobs.len());
            for job in &request.jobs {
                let resolved = match job.target_public_id {
                    None => (None, job.spec_json.clone()),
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
                        let spec_json = enrich_batch_spec(
                            &job.spec_json,
                            found,
                            parsed_config.as_ref(),
                            BatchSpecBudget::DefaultFromTarget,
                        );
                        (Some(found.id), spec_json)
                    },
                };
                resolved_targets.push(resolved);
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
                .zip(resolved_targets)
                .map(|(job, (target_id, spec_json))| database::queries::runs::NewJob {
                    run_id: run.id,
                    target_id,
                    name: job.name.clone(),
                    kind: job.kind,
                    depends_on: job.depends_on.clone(),
                    required_arch: job.required_arch,
                    required_labels: job.required_labels.clone(),
                    spec_json,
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
                                failure_cause: None,
                                retried: None,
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
            let wait_targets: Vec<database::queries::ci_runs::JobWaitTarget> = jobs
                .iter()
                .map(database::queries::runs::JobRow::to_wait_target)
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .flatten()
                .collect();
            let wait_reasons =
                database::queries::ci_runs::load_job_wait_reasons(connection, &wait_targets)
                    .await?;
            let measured_targets: Vec<(
                database::types::JobId,
                database::types::NonNegativeSmallint,
            )> = jobs.iter().map(|job| (job.id, job.attempt)).collect();
            let expected_keys: Vec<(database::types::JobName, database::types::WorkerArch)> =
                jobs.iter().map(|job| (job.name.clone(), job.required_arch)).collect();
            let measured_sizes = database::queries::job_resources::load_measured_sizes_for_jobs(
                connection,
                &measured_targets,
            )
            .await?;
            let expected_sizes = database::queries::job_resources::load_expected_sizes(
                connection,
                run.project_id,
                &expected_keys,
            )
            .await?;
            let artifacts =
                database::queries::runs::list_artifacts_for_run(connection, run.id, None, false)
                    .await?;
            let project_public_id =
                database::queries::projects::get_public_id_by_id(connection, run.project_id)
                    .await?;
            let project_slug =
                database::queries::metrics::get_project_slug(connection, run.project_id).await?;
            Ok((
                GetRunOutcome::Found {
                    project_public_id,
                    run: Box::new(run),
                    jobs,
                    wait_reasons,
                    measured_sizes,
                    expected_sizes,
                    artifacts,
                },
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
    acknowledge_crash_with_group(pool, artifact_public_id, false).await
}

pub async fn acknowledge_crash_with_group(
    pool: &database::Pool,
    artifact_public_id: database::types::Uuidv7,
    acknowledge_matching_signature: bool,
) -> Result<AcknowledgeCrashOutcome, database::Error> {
    let outcome = pool
        .write(async move |connection| {
            if acknowledge_matching_signature {
                let Some((target_artifact, target_job, project_id)) =
                    database::queries::fuzz::get_artifact_project_and_job(
                        connection,
                        artifact_public_id,
                    )
                    .await?
                else {
                    return Ok(AcknowledgeCrashOutcome::NotFound);
                };
                let targets =
                    database::queries::projects::list_targets_for_project(connection, project_id)
                        .await?;
                let targets_by_id: std::collections::BTreeMap<database::types::TargetId, String> =
                    targets
                        .iter()
                        .map(|target| (target.id, target.name.clone().into_string()))
                        .collect();
                let target_signature = crate::fuzz::resolve_crash_signature(
                    &target_artifact,
                    &target_job,
                    &targets_by_id,
                );
                let unacked = database::queries::fuzz::list_unacknowledged_project_crash_artifacts(
                    connection, project_id,
                )
                .await?;
                let unacked = unacked.rows();
                let mut job_ids: Vec<database::types::JobId> =
                    unacked.iter().map(|item| item.job_id).collect();
                job_ids.sort_unstable();
                job_ids.dedup();
                let jobs: std::collections::BTreeMap<
                    database::types::JobId,
                    database::queries::runs::JobRow,
                > = database::queries::fuzz::list_jobs_by_ids(connection, &job_ids)
                    .await?
                    .into_iter()
                    .map(|row| (row.id, row))
                    .collect();
                let matching_ids: Vec<database::types::JobArtifactId> = unacked
                    .iter()
                    .filter(|item| {
                        item.id == target_artifact.id
                            || jobs.get(&item.job_id).is_some_and(|job| {
                                crate::fuzz::resolve_crash_signature(item, job, &targets_by_id)
                                    == target_signature
                            })
                    })
                    .map(|item| item.id)
                    .collect();
                let updated =
                    database::queries::fuzz::acknowledge_crashes_by_ids(connection, &matching_ids)
                        .await?;
                assert!(updated <= matching_ids.len());
            }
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

pub async fn record_job_artifact_for_lease(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    lease_id: database::types::LeaseId,
    input: database::queries::runs::NewJobArtifact,
    payload: Option<Vec<u8>>,
) -> Result<UploadJobArtifactOutcome, database::Error> {
    if let Some(bytes) = payload.as_ref() {
        if bytes.len() > artifact_payload_bytes_max(input.kind) {
            return Ok(UploadJobArtifactOutcome::PayloadTooLarge);
        }
        let expected_size = usize::try_from(*input.size_bytes).ok();
        if expected_size != Some(bytes.len()) {
            return Ok(UploadJobArtifactOutcome::SizeMismatch);
        }
        let actual_digest: [u8; 32] = sha2::Sha256::digest(bytes).into();
        if actual_digest.as_slice() != input.sha256.as_bytes() {
            return Ok(UploadJobArtifactOutcome::DigestMismatch);
        }
    }
    let junit_report = payload
        .as_deref()
        .filter(|_| input.kind == database::types::ArtifactKind::JunitReport)
        .map(|bytes| crate::junit::parse_junit_artifact(&input.relative_path, bytes));
    let outcome = pool
        .write(async move |connection| {
            let outcome = database::queries::runs::record_job_artifact_for_lease(
                connection,
                worker_id,
                lease_id,
                &input,
                payload.as_deref(),
            )
            .await?;
            if let database::queries::runs::RecordJobArtifactOutcome::Created(row) = &outcome
                && let Some(report) = &junit_report
            {
                crate::junit::merge_leased_job_test_report(connection, row, report.clone()).await?;
            }
            Ok(outcome)
        })
        .await?;
    Ok(match outcome {
        database::queries::runs::RecordJobArtifactOutcome::Created(row) => {
            UploadJobArtifactOutcome::Created(row)
        },
        database::queries::runs::RecordJobArtifactOutcome::AlreadyPresent(row) => {
            UploadJobArtifactOutcome::AlreadyPresent(row)
        },
        database::queries::runs::RecordJobArtifactOutcome::StaleLease => {
            UploadJobArtifactOutcome::StaleLease
        },
        database::queries::runs::RecordJobArtifactOutcome::Conflict => {
            UploadJobArtifactOutcome::Conflict
        },
        database::queries::runs::RecordJobArtifactOutcome::TooManyArtifacts => {
            UploadJobArtifactOutcome::TooManyArtifacts
        },
        database::queries::runs::RecordJobArtifactOutcome::OutsideLeasedAttempt => {
            UploadJobArtifactOutcome::OutsideLeasedAttempt
        },
    })
}

pub async fn get_artifact_payload(
    pool: &database::Pool,
    artifact_public_id: database::types::Uuidv7,
) -> Result<GetArtifactPayloadOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(found) =
            database::queries::runs::get_artifact_with_payload(connection, artifact_public_id)
                .await?
        else {
            return Ok(GetArtifactPayloadOutcome::NotFound);
        };
        Ok(GetArtifactPayloadOutcome::Found {
            job_public_id: found.job_public_id,
            artifact: Box::new(found.artifact),
            payload: found.payload,
        })
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListUpstreamStepArtifactsOutcome {
    Listed {
        job_name: database::types::JobName,
        artifacts: Vec<database::queries::runs::JobArtifactRow>,
    },
    StaleLease,
    NotInDependsOn,
    UpstreamJobNotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetUpstreamStepArtifactPayloadOutcome {
    Found {
        job_name: database::types::JobName,
        artifact: Box<database::queries::runs::JobArtifactRow>,
        payload: Option<Vec<u8>>,
    },
    StaleLease,
    NotFound,
}

pub async fn list_upstream_step_artifacts_for_lease(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    lease_id: database::types::LeaseId,
    job_id: database::types::JobId,
    upstream_job_name: database::types::JobName,
) -> Result<ListUpstreamStepArtifactsOutcome, database::Error> {
    let outcome = pool
        .read(async move |connection| {
            database::queries::runs::list_upstream_step_artifacts_for_lease(
                connection,
                worker_id,
                lease_id,
                job_id,
                &upstream_job_name,
            )
            .await
        })
        .await?;
    Ok(match outcome {
        database::queries::runs::ListUpstreamStepArtifactsOutcome::Listed {
            job_name,
            artifacts,
        } => ListUpstreamStepArtifactsOutcome::Listed { job_name, artifacts },
        database::queries::runs::ListUpstreamStepArtifactsOutcome::StaleLease => {
            ListUpstreamStepArtifactsOutcome::StaleLease
        },
        database::queries::runs::ListUpstreamStepArtifactsOutcome::NotInDependsOn => {
            ListUpstreamStepArtifactsOutcome::NotInDependsOn
        },
        database::queries::runs::ListUpstreamStepArtifactsOutcome::UpstreamJobNotFound => {
            ListUpstreamStepArtifactsOutcome::UpstreamJobNotFound
        },
    })
}

pub async fn get_upstream_step_artifact_payload_for_lease(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    lease_id: database::types::LeaseId,
    job_id: database::types::JobId,
    artifact_public_id: database::types::Uuidv7,
) -> Result<GetUpstreamStepArtifactPayloadOutcome, database::Error> {
    let outcome = pool
        .read(async move |connection| {
            database::queries::runs::get_upstream_step_artifact_payload_for_lease(
                connection,
                worker_id,
                lease_id,
                job_id,
                artifact_public_id,
            )
            .await
        })
        .await?;
    Ok(match outcome {
        database::queries::runs::GetUpstreamStepArtifactPayloadOutcome::Found {
            job_name,
            artifact,
            payload,
        } => GetUpstreamStepArtifactPayloadOutcome::Found { job_name, artifact, payload },
        database::queries::runs::GetUpstreamStepArtifactPayloadOutcome::StaleLease => {
            GetUpstreamStepArtifactPayloadOutcome::StaleLease
        },
        database::queries::runs::GetUpstreamStepArtifactPayloadOutcome::NotFound => {
            GetUpstreamStepArtifactPayloadOutcome::NotFound
        },
    })
}
