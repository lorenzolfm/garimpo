use tracing::Instrument as _;

pub(crate) struct Projects {
    pub(crate) state: crate::state::AppState,
}

pub(crate) struct Runs {
    pub(crate) state: crate::state::AppState,
}

const LABELS_MAX: usize = 32;
const LABEL_BYTES_MAX: usize = 64;
const DEPENDS_ON_MAX: usize = 64;
const JOB_MAX_ATTEMPTS_LIMIT: i16 = 100;

fn proto_visibility(value: database::types::ProjectVisibility) -> i32 {
    match value {
        database::types::ProjectVisibility::Public => {
            crate::proto::ProjectVisibility::Public.into()
        },
        database::types::ProjectVisibility::Private => {
            crate::proto::ProjectVisibility::Private.into()
        },
    }
}

fn proto_mode(value: database::types::ProjectMode) -> i32 {
    match value {
        database::types::ProjectMode::Gate => crate::proto::ProjectMode::Gate.into(),
        database::types::ProjectMode::Shadow => crate::proto::ProjectMode::Shadow.into(),
    }
}

fn proto_job_kind(value: database::types::JobKind) -> i32 {
    match value {
        database::types::JobKind::NixEval => crate::proto::JobKind::NixEval.into(),
        database::types::JobKind::NixBuild => crate::proto::JobKind::NixBuild.into(),
        database::types::JobKind::Step => crate::proto::JobKind::Step.into(),
        database::types::JobKind::Fuzz => crate::proto::JobKind::Fuzz.into(),
        database::types::JobKind::Mutation => crate::proto::JobKind::Mutation.into(),
    }
}

fn proto_worker_arch(value: database::types::WorkerArch) -> i32 {
    match value {
        database::types::WorkerArch::X86_64 => crate::proto::WorkerArch::X8664.into(),
        database::types::WorkerArch::Aarch64 => crate::proto::WorkerArch::Aarch64.into(),
        database::types::WorkerArch::I686 => crate::proto::WorkerArch::I686.into(),
    }
}

fn proto_trigger_event(value: database::types::RunTriggerEvent) -> i32 {
    match value {
        database::types::RunTriggerEvent::Push => crate::proto::RunTriggerEvent::Push.into(),
        database::types::RunTriggerEvent::PullRequest => {
            crate::proto::RunTriggerEvent::PullRequest.into()
        },
        database::types::RunTriggerEvent::Manual => crate::proto::RunTriggerEvent::Manual.into(),
        database::types::RunTriggerEvent::Schedule => {
            crate::proto::RunTriggerEvent::Schedule.into()
        },
        database::types::RunTriggerEvent::Idle => crate::proto::RunTriggerEvent::Idle.into(),
    }
}

pub(super) fn proto_run_state(value: database::types::RunState) -> i32 {
    match value {
        database::types::RunState::Held => crate::proto::RunState::Held.into(),
        database::types::RunState::Pending => crate::proto::RunState::Pending.into(),
        database::types::RunState::Waiting => crate::proto::RunState::Waiting.into(),
        database::types::RunState::Running => crate::proto::RunState::Running.into(),
        database::types::RunState::Succeeded => crate::proto::RunState::Succeeded.into(),
        database::types::RunState::Failed => crate::proto::RunState::Failed.into(),
        database::types::RunState::Cancelled => crate::proto::RunState::Cancelled.into(),
    }
}

fn proto_cancel_reason(value: database::types::RunCancelReason) -> i32 {
    match value {
        database::types::RunCancelReason::UserRequested => {
            crate::proto::RunCancelReason::UserRequested.into()
        },
        database::types::RunCancelReason::Superseded => {
            crate::proto::RunCancelReason::Superseded.into()
        },
        database::types::RunCancelReason::Timeout => crate::proto::RunCancelReason::Timeout.into(),
        database::types::RunCancelReason::Untrusted => {
            crate::proto::RunCancelReason::Untrusted.into()
        },
    }
}

fn proto_job_state(value: database::types::JobState) -> i32 {
    match value {
        database::types::JobState::Queued => crate::proto::JobState::Queued.into(),
        database::types::JobState::Leased => crate::proto::JobState::Leased.into(),
        database::types::JobState::Running => crate::proto::JobState::Running.into(),
        database::types::JobState::Stopping => crate::proto::JobState::Stopping.into(),
        database::types::JobState::Succeeded => crate::proto::JobState::Succeeded.into(),
        database::types::JobState::Failed => crate::proto::JobState::Failed.into(),
        database::types::JobState::Cancelled => crate::proto::JobState::Cancelled.into(),
        database::types::JobState::TimedOut => crate::proto::JobState::TimedOut.into(),
        database::types::JobState::WorkerLost => crate::proto::JobState::WorkerLost.into(),
        database::types::JobState::Crashed => crate::proto::JobState::Crashed.into(),
        database::types::JobState::Incomplete => crate::proto::JobState::Incomplete.into(),
        database::types::JobState::Preempted => crate::proto::JobState::Preempted.into(),
    }
}

fn proto_artifact_kind(value: database::types::ArtifactKind) -> i32 {
    match value {
        database::types::ArtifactKind::Crash => crate::proto::ArtifactKind::Crash.into(),
        database::types::ArtifactKind::CorpusSummary => {
            crate::proto::ArtifactKind::CorpusSummary.into()
        },
        database::types::ArtifactKind::MutationReport => {
            crate::proto::ArtifactKind::MutationReport.into()
        },
        database::types::ArtifactKind::JunitReport => {
            crate::proto::ArtifactKind::JunitReport.into()
        },
        database::types::ArtifactKind::StepArtifact => {
            crate::proto::ArtifactKind::StepArtifact.into()
        },
    }
}

fn proto_project(
    row: &database::queries::projects::ProjectRow,
    indexes: &blind_index::Indexes,
) -> crate::proto::DomainProject {
    let badge_token = match row.visibility {
        database::types::ProjectVisibility::Public => None,
        database::types::ProjectVisibility::Private => {
            Some(crate::rest::badges::badge_token(indexes, row.public_id))
        },
    };
    crate::proto::DomainProject {
        id: *row.id,
        public_id: row.public_id.to_string(),
        slug: row.slug.clone().into_string(),
        github_owner: row.github_owner.clone().into_string(),
        github_repo: row.github_repo.clone().into_string(),
        github_repo_id: row.github_repo_id.map(|id| *id),
        installation_id: row.installation_id.map(|id| *id),
        default_branch: row.default_branch.clone().into_string(),
        visibility: proto_visibility(row.visibility),
        trusted_authors_only: row.trusted_authors_only,
        trusted_authors: row.trusted_authors.iter().flatten().cloned().collect(),
        allow_forks: row.allow_forks,
        default_labels: row.default_labels.iter().flatten().cloned().collect(),
        synced_config_toml: row.synced_config_toml.as_ref().map(|v| v.clone().into_string()),
        config_override_toml: row.config_override_toml.as_ref().map(|v| v.clone().into_string()),
        enabled: row.enabled,
        created_at: Some(crate::grpc::timestamp(row.created_at)),
        updated_at: Some(crate::grpc::timestamp(row.updated_at)),
        managed_in_git: row.managed_in_git.is_some(),
        mode: proto_mode(row.effective_mode()),
        config_sync_error: row.config_sync_error.clone(),
        config_sync_error_at: row.config_sync_error_at.map(crate::grpc::timestamp),
        badge_token,
        hold_bot_pull_requests: row.hold_bot_pull_requests.is_some(),
    }
}

fn proto_target_admissibility(
    value: &features::batch::BatchTargetAdmissibility,
) -> crate::proto::TargetAdmissibility {
    let status = match value {
        features::batch::BatchTargetAdmissibility::Admissible => {
            crate::proto::TargetAdmissibilityStatus::Admissible.into()
        },
        features::batch::BatchTargetAdmissibility::Inadmissible(_) => {
            crate::proto::TargetAdmissibilityStatus::Inadmissible.into()
        },
        features::batch::BatchTargetAdmissibility::Unknown => {
            crate::proto::TargetAdmissibilityStatus::Unknown.into()
        },
    };
    crate::proto::TargetAdmissibility { status, reason: value.reason().map(str::to_owned) }
}

fn proto_target(
    project_public_id: database::types::Uuidv7,
    row: &database::queries::projects::TargetRow,
    admissibility: Option<&features::batch::BatchTargetAdmissibility>,
) -> crate::proto::Target {
    crate::proto::Target {
        public_id: row.public_id.to_string(),
        project_public_id: project_public_id.to_string(),
        name: row.name.clone().into_string(),
        kind: proto_job_kind(row.kind),
        image: row.image.as_ref().map(|v| v.clone().into_string()),
        cpu_millicores: *row.cpu_millicores,
        memory_mib: *row.memory_mib,
        default_duration_seconds: *row.default_duration_seconds,
        enabled: row.enabled,
        created_at: Some(crate::grpc::timestamp(row.created_at)),
        updated_at: Some(crate::grpc::timestamp(row.updated_at)),
        admissibility: admissibility.map(proto_target_admissibility),
    }
}

pub(super) fn proto_run(
    project_public_id: database::types::Uuidv7,
    row: &database::queries::runs::RunRow,
) -> crate::proto::DomainRun {
    crate::proto::DomainRun {
        public_id: row.public_id.to_string(),
        project_public_id: project_public_id.to_string(),
        trigger_event: proto_trigger_event(row.trigger_event),
        ref_name: row.ref_name.clone().into_string(),
        head_sha: row.head_sha.to_string(),
        base_sha: row.base_sha.map(|sha| sha.to_string()),
        pr_number: row.pr_number.map(|num| {
            u32::try_from(*num)
                .unwrap_or_else(|_| unreachable!("PositiveInteger is positive and fits in u32"))
        }),
        actor: row.actor.clone().into_string(),
        state: proto_run_state(row.state),
        cancel_reason: row.cancel_reason.map(proto_cancel_reason),
        version: *row.version,
        created_at: Some(crate::grpc::timestamp(row.created_at)),
        started_at: row.started_at.map(crate::grpc::timestamp),
        finished_at: row.finished_at.map(crate::grpc::timestamp),
        updated_at: Some(crate::grpc::timestamp(row.updated_at)),
        id: *row.id,
        activity: Some(crate::grpc::proto_run_activity(row.activity())),
    }
}

pub(super) fn proto_job(row: &database::queries::runs::JobRow) -> crate::proto::DomainJob {
    crate::proto::DomainJob {
        public_id: row.public_id.to_string(),
        name: row.name.clone().into_string(),
        kind: proto_job_kind(row.kind),
        depends_on: row.depends_on.iter().flatten().cloned().collect(),
        required_arch: proto_worker_arch(row.required_arch),
        required_labels: row.required_labels.iter().flatten().cloned().collect(),
        spec_json: row.spec_json.to_string(),
        state: match row.skip_reason() {
            Some(_) => crate::proto::JobState::Skipped.into(),
            None => proto_job_state(row.state),
        },
        attempt: u32::try_from(*row.attempt)
            .unwrap_or_else(|_| unreachable!("NonNegativeSmallint fits in u32")),
        max_attempts: u32::try_from(*row.max_attempts)
            .unwrap_or_else(|_| unreachable!("PositiveSmallint fits in u32")),
        lease_id: *row.lease_id,
        summary_json: row.summary_json.to_string(),
        exit_code: row.exit_code,
        created_at: Some(crate::grpc::timestamp(row.created_at)),
        started_at: row.started_at.map(crate::grpc::timestamp),
        stopping_at: row.stopping_at.map(crate::grpc::timestamp),
        finished_at: row.finished_at.map(crate::grpc::timestamp),
        updated_at: Some(crate::grpc::timestamp(row.updated_at)),
        id: *row.id,
        wait_reason: None,
        placement: row.placement.as_deref().map(str::to_owned),
        measured_size: None,
        expected_size: None,
        retry_at: row.retry_at.map(crate::grpc::timestamp),
        lost_on_workers: row
            .lost_on_workers
            .as_ref()
            .map_or_else(Vec::new, database::types::ci::LostWorkers::to_strings),
        lost_lease_terminal: row.ended_by_lost_lease(),
    }
}

fn proto_artifact(
    job_public_id: &str,
    row: &database::queries::runs::JobArtifactRow,
) -> crate::proto::JobArtifact {
    crate::proto::JobArtifact {
        public_id: row.public_id.to_string(),
        job_public_id: job_public_id.to_owned(),
        kind: proto_artifact_kind(row.kind),
        relative_path: row.relative_path.clone().into_string(),
        size_bytes: *row.size_bytes,
        sha256: row.sha256.as_bytes().to_vec(),
        metadata_json: row.metadata_json.to_string(),
        acknowledged_at: row.acknowledged_at.map(crate::grpc::timestamp),
        created_at: Some(crate::grpc::timestamp(row.created_at)),
    }
}

pub(super) fn parse_uuid(
    field: &'static str,
    raw: &str,
) -> Result<database::types::Uuidv7, tonic::Status> {
    raw.parse::<database::types::Uuidv7>()
        .map_err(|error| tonic::Status::invalid_argument(format!("{field}: {error}")))
}

pub(super) fn parse_limit(
    raw: Option<u32>,
    max: u16,
) -> Result<std::num::NonZeroU16, tonic::Status> {
    let value = match raw {
        None => max,
        Some(0) => return Err(tonic::Status::invalid_argument("limit must be at least 1")),
        Some(n) => {
            let narrowed = u16::try_from(n).map_err(|_| {
                tonic::Status::invalid_argument(format!("limit must be at most {max}"))
            })?;
            if narrowed > max {
                return Err(tonic::Status::invalid_argument(format!(
                    "limit must be at most {max}"
                )));
            }
            narrowed
        },
    };
    Ok(std::num::NonZeroU16::new(value)
        .unwrap_or_else(|| unreachable!("validated limit is positive")))
}

fn is_valid_label(label: &str) -> bool {
    if label.is_empty() || label.len() > LABEL_BYTES_MAX {
        return false;
    }
    let bytes = label.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return false;
    }
    if !bytes[bytes.len() - 1].is_ascii_lowercase() && !bytes[bytes.len() - 1].is_ascii_digit() {
        return false;
    }
    let mut prev_sep = false;
    for &byte in bytes {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() {
            prev_sep = false;
        } else if matches!(byte, b'.' | b'_' | b'-') {
            if prev_sep {
                return false;
            }
            prev_sep = true;
        } else {
            return false;
        }
    }
    true
}

fn validate_labels(field: &'static str, labels: &[String]) -> Result<(), tonic::Status> {
    if labels.len() > LABELS_MAX {
        return Err(tonic::Status::invalid_argument(format!(
            "{field}: at most {LABELS_MAX} labels allowed"
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    for label in labels {
        if !is_valid_label(label) {
            return Err(tonic::Status::invalid_argument(format!("{field}: invalid label")));
        }
        if !seen.insert(label.as_str()) {
            return Err(tonic::Status::invalid_argument(format!("{field}: duplicate label")));
        }
    }
    Ok(())
}

#[tonic::async_trait]
impl crate::grpc::whole::public::ProjectsService for Projects {
    const UPSERT_DOMAIN_PROJECT_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const SYNC_PROJECT_CONFIG_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_DOMAIN_PROJECTS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_PROJECT_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const SET_PROJECT_ENABLED_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const SET_TARGET_ENABLED_TRANSACTIONS: database::Budget = database::Budget::of(1);

    async fn upsert_domain_project(
        &self,
        request: tonic::Request<crate::grpc::whole::public::UpsertDomainProjectRequest>,
    ) -> Result<tonic::Response<crate::proto::UpsertDomainProjectResponse>, tonic::Status> {
        let req = request.into_inner();
        let slug = req
            .slug
            .parse::<database::types::ProjectSlug>()
            .map_err(|error| tonic::Status::invalid_argument(format!("slug: {error}")))?;
        let github_owner = req
            .github_owner
            .parse::<database::types::GithubLogin>()
            .map_err(|error| tonic::Status::invalid_argument(format!("github_owner: {error}")))?;
        let github_repo = req
            .github_repo
            .parse::<database::types::GithubRepoName>()
            .map_err(|error| tonic::Status::invalid_argument(format!("github_repo: {error}")))?;
        let github_repo_id = database::types::PositiveBigint::try_from(req.github_repo_id)
            .map_err(|error| tonic::Status::invalid_argument(format!("github_repo_id: {error}")))?;
        let installation_id = database::types::PositiveBigint::try_from(req.installation_id)
            .map_err(|error| {
                tonic::Status::invalid_argument(format!("installation_id: {error}"))
            })?;
        let default_branch = database::types::NonEmptyText::try_from(req.default_branch)
            .map_err(|error| tonic::Status::invalid_argument(format!("default_branch: {error}")))?;
        let visibility = match req.visibility.visibility {
            crate::grpc::whole::public::project_visibility_choice::Visibility::Public(()) => {
                database::types::ProjectVisibility::Public
            },
            crate::grpc::whole::public::project_visibility_choice::Visibility::Private(()) => {
                database::types::ProjectVisibility::Private
            },
        };
        let trust_policy = match req.trust_policy.policy {
            crate::grpc::whole::public::trust_policy_choice::Policy::TrustedAuthorsOnly(policy) => {
                let authors = database::types::ci::TrustedAuthors::parse(policy.trusted_authors)
                    .map_err(|error| {
                        tonic::Status::invalid_argument(format!("trusted_authors: {error}"))
                    })?;
                database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                    authors,
                    allow_forks: policy.allow_forks,
                }
            },
            crate::grpc::whole::public::trust_policy_choice::Policy::AnyAuthor(()) => {
                database::types::ci::TrustPolicy::AnyAuthor
            },
        };
        validate_labels("default_labels", &req.default_labels)?;
        let config_override_toml = req
            .config_override_toml
            .map(|raw| {
                features::projects::validate_config_toml(&raw).map_err(|error| {
                    tonic::Status::invalid_argument(format!("config_override_toml: {error}"))
                })
            })
            .transpose()?;

        let input = database::queries::projects::UpsertProject {
            slug,
            github_owner,
            github_repo,
            github_repo_id,
            installation_id,
            default_branch,
            visibility,
            trust_policy,
            default_labels: req.default_labels,
            config_override_toml,
            enabled: req.enabled,
        };
        match features::projects::upsert(&self.state.database, input)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::projects::UpsertProjectOutcome::Upserted(row) => {
                Ok(tonic::Response::new(crate::proto::UpsertDomainProjectResponse {
                    project: Some(proto_project(&row, &self.state.indexes)),
                }))
            },
            features::projects::UpsertProjectOutcome::ManagedInGit => {
                Err(tonic::Status::failed_precondition(
                    "project is managed in git; edit projects.toml instead",
                ))
            },
        }
    }

    async fn sync_project_config(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SyncProjectConfigRequest>,
    ) -> Result<tonic::Response<crate::proto::SyncProjectConfigResponse>, tonic::Status> {
        let req = request.into_inner();
        let slug = req
            .slug
            .parse::<database::types::ProjectSlug>()
            .map_err(|error| tonic::Status::invalid_argument(format!("slug: {error}")))?;
        let outcome = features::projects::sync_config(&self.state.database, slug, &req.config_toml)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::projects::SyncProjectConfigOutcome::Synced { project, targets } => {
                let project_public_id = project.public_id;
                Ok(tonic::Response::new(crate::proto::SyncProjectConfigResponse {
                    project: Some(proto_project(&project, &self.state.indexes)),
                    targets: targets
                        .iter()
                        .map(|target| proto_target(project_public_id, target, None))
                        .collect(),
                }))
            },
            features::projects::SyncProjectConfigOutcome::NotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
            features::projects::SyncProjectConfigOutcome::InvalidConfig(message) => {
                Err(tonic::Status::invalid_argument(message))
            },
        }
    }

    async fn list_domain_projects(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListDomainProjectsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListDomainProjectsResponse>, tonic::Status> {
        let req = request.into_inner();
        if let Some(after_id) = req.after
            && after_id <= 0
        {
            return Err(tonic::Status::invalid_argument("after must be positive"));
        }
        let limit = parse_limit(req.limit, database::queries::projects::LIST_LIMIT_MAX)?;
        let page =
            features::projects::list(&self.state.database, req.include_disabled, req.after, limit)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        let next_after = page.next_after;
        let projects = page
            .projects
            .iter()
            .map(|item| {
                let project_public_id = item.project.public_id;
                crate::proto::ProjectWithTargets {
                    project: Some(proto_project(&item.project, &self.state.indexes)),
                    targets: item
                        .targets
                        .iter()
                        .map(|target| {
                            proto_target(
                                project_public_id,
                                target,
                                item.admissibility.get(&target.id),
                            )
                        })
                        .collect(),
                }
            })
            .collect();
        Ok(tonic::Response::new(crate::proto::ListDomainProjectsResponse { projects, next_after }))
    }

    async fn get_project(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetProjectRequest>,
    ) -> Result<tonic::Response<crate::proto::GetProjectResponse>, tonic::Status> {
        let req = request.into_inner();
        let outcome = match req.lookup {
            crate::grpc::whole::public::get_project_request::Lookup::PublicId(raw) => {
                let public_id = parse_uuid("public_id", &raw)?;
                features::projects::get_by_public_id(&self.state.database, public_id).await
            },
            crate::grpc::whole::public::get_project_request::Lookup::Slug(raw) => {
                let slug = raw
                    .parse::<database::types::ProjectSlug>()
                    .map_err(|error| tonic::Status::invalid_argument(format!("slug: {error}")))?;
                features::projects::get_by_slug(&self.state.database, slug).await
            },
        }
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::projects::GetProjectOutcome::Found { project, targets, admissibility } => {
                let project_public_id = project.public_id;
                Ok(tonic::Response::new(crate::proto::GetProjectResponse {
                    project: Some(proto_project(&project, &self.state.indexes)),
                    targets: targets
                        .iter()
                        .map(|target| {
                            proto_target(project_public_id, target, admissibility.get(&target.id))
                        })
                        .collect(),
                }))
            },
            features::projects::GetProjectOutcome::NotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn set_project_enabled(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetProjectEnabledRequest>,
    ) -> Result<tonic::Response<crate::proto::SetProjectEnabledResponse>, tonic::Status> {
        let req = request.into_inner();
        let public_id = parse_uuid("public_id", &req.public_id)?;
        let enabled = match req.switch {
            crate::grpc::whole::public::set_project_enabled_request::Switch::On(()) => true,
            crate::grpc::whole::public::set_project_enabled_request::Switch::Off(()) => false,
        };
        let outcome =
            features::projects::set_project_enabled(&self.state.database, public_id, enabled)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::projects::SetProjectEnabledOutcome::Updated(project) => {
                Ok(tonic::Response::new(crate::proto::SetProjectEnabledResponse {
                    project: Some(proto_project(&project, &self.state.indexes)),
                }))
            },
            features::projects::SetProjectEnabledOutcome::NotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
            features::projects::SetProjectEnabledOutcome::ManagedInGit => {
                Err(tonic::Status::failed_precondition(
                    "project is managed in git; edit projects.toml instead",
                ))
            },
        }
    }

    async fn set_target_enabled(
        &self,
        request: tonic::Request<crate::grpc::whole::public::SetTargetEnabledRequest>,
    ) -> Result<tonic::Response<crate::proto::SetTargetEnabledResponse>, tonic::Status> {
        let req = request.into_inner();
        let target_public_id = parse_uuid("target_public_id", &req.target_public_id)?;
        let enabled = match req.switch {
            crate::grpc::whole::public::set_target_enabled_request::Switch::On(()) => true,
            crate::grpc::whole::public::set_target_enabled_request::Switch::Off(()) => false,
        };
        let outcome =
            features::projects::set_target_enabled(&self.state.database, target_public_id, enabled)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::projects::SetTargetEnabledOutcome::Updated { project_public_id, target } => {
                Ok(tonic::Response::new(crate::proto::SetTargetEnabledResponse {
                    target: Some(proto_target(project_public_id, &target, None)),
                }))
            },
            features::projects::SetTargetEnabledOutcome::NotFound => {
                Err(tonic::Status::not_found("target not found"))
            },
        }
    }
}

pub(crate) struct ArtifactPayloadStream {
    artifact: Option<crate::proto::JobArtifact>,
    payload: Vec<u8>,
    offset: usize,
}

impl tonic::codegen::tokio_stream::Stream for ArtifactPayloadStream {
    type Item = Result<crate::proto::GetArtifactPayloadResponse, tonic::Status>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        _context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        if let Some(artifact) = self.artifact.take() {
            return std::task::Poll::Ready(Some(Ok(crate::proto::GetArtifactPayloadResponse {
                payload: Some(crate::proto::get_artifact_payload_response::Payload::Artifact(
                    artifact,
                )),
            })));
        }
        if self.offset >= self.payload.len() {
            return std::task::Poll::Ready(None);
        }
        let end = self
            .offset
            .saturating_add(features::runs::ARTIFACT_CHUNK_BYTES_MAX)
            .min(self.payload.len());
        let chunk = self.payload[self.offset..end].to_vec();
        self.offset = end;
        std::task::Poll::Ready(Some(Ok(crate::proto::GetArtifactPayloadResponse {
            payload: Some(crate::proto::get_artifact_payload_response::Payload::Chunk(chunk)),
        })))
    }
}

fn proto_fuzz_metrics(metrics: &features::fuzz::FuzzMetrics) -> crate::proto::FuzzMetrics {
    crate::proto::FuzzMetrics {
        crashes_found: metrics.crashes_found,
        executions: metrics.executions,
        execs_per_sec: metrics.execs_per_sec,
        coverage_edges: metrics.coverage_edges,
        features: metrics.features,
        corpus_files: metrics.corpus_files,
        corpus_total_bytes: metrics.corpus_total_bytes,
        peak_rss_mb: metrics.peak_rss_mb,
    }
}

fn proto_previous_fuzz_run(
    previous: &features::fuzz::PreviousFuzzRun,
) -> crate::proto::PreviousFuzzRun {
    crate::proto::PreviousFuzzRun {
        run_id: *previous.run_id,
        job_id: *previous.job_id,
        state: proto_job_state(previous.state),
        finished_at: previous.finished_at.map(crate::grpc::timestamp),
        metrics: Some(proto_fuzz_metrics(&previous.metrics)),
    }
}

fn proto_crash_kind(kind: features::fuzz::CrashKind) -> i32 {
    match kind {
        features::fuzz::CrashKind::Panic => i32::from(crate::proto::CrashKind::Panic),
        features::fuzz::CrashKind::Asan => i32::from(crate::proto::CrashKind::Asan),
        features::fuzz::CrashKind::Oom => i32::from(crate::proto::CrashKind::Oom),
        features::fuzz::CrashKind::Timeout => i32::from(crate::proto::CrashKind::Timeout),
        features::fuzz::CrashKind::Leak => i32::from(crate::proto::CrashKind::Leak),
        features::fuzz::CrashKind::SlowUnit => i32::from(crate::proto::CrashKind::SlowUnit),
        features::fuzz::CrashKind::Crash => i32::from(crate::proto::CrashKind::Crash),
    }
}

fn proto_fuzz_job_crash_ref(
    item: &features::fuzz::FuzzJobCrashRef,
) -> crate::proto::FuzzJobCrashRef {
    crate::proto::FuzzJobCrashRef {
        artifact_public_id: item.artifact_public_id.to_string(),
        signature: item.signature.clone(),
        kind: proto_crash_kind(item.kind),
        filename: item.filename.clone(),
        size_bytes: item.size_bytes,
        sha256_hex: item.sha256_hex.clone(),
        error_summary: item.error_summary.clone(),
        acknowledged_at: item.acknowledged_at.map(crate::grpc::timestamp),
        created_at: Some(crate::grpc::timestamp(item.created_at)),
    }
}

fn proto_crash_group(group: &features::fuzz::CrashGroup) -> crate::proto::CrashGroup {
    crate::proto::CrashGroup {
        signature: group.signature.clone(),
        target_name: group.target_name.clone(),
        kind: proto_crash_kind(group.kind),
        latest_artifact_public_id: group.latest_artifact_public_id.to_string(),
        latest_run_id: *group.latest_run_id,
        latest_job_id: *group.latest_job_id,
        latest_commit_sha: group.latest_commit_sha.clone(),
        filename: group.filename.clone(),
        size_bytes: group.size_bytes,
        sha256_hex: group.sha256_hex.clone(),
        error_summary: group.error_summary.clone(),
        occurrence_count: group.occurrence_count,
        first_seen_at: Some(crate::grpc::timestamp(group.first_seen_at)),
        last_seen_at: Some(crate::grpc::timestamp(group.last_seen_at)),
        acknowledged_at: group.acknowledged_at.map(crate::grpc::timestamp),
    }
}

fn proto_crash_occurrence(item: &features::fuzz::CrashOccurrence) -> crate::proto::CrashOccurrence {
    crate::proto::CrashOccurrence {
        artifact_public_id: item.artifact_public_id.to_string(),
        run_id: *item.run_id,
        job_id: *item.job_id,
        commit_sha: item.commit_sha.clone(),
        acknowledged_at: item.acknowledged_at.map(crate::grpc::timestamp),
        created_at: Some(crate::grpc::timestamp(item.created_at)),
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::RunsService for Runs {
    const TRIGGER_RUN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const CANCEL_RUN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_RUNS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_RUN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_ARTIFACTS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const ACKNOWLEDGE_CRASH_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_ARTIFACT_PAYLOAD_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_MUTATION_JOBS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_MUTATION_REPORT_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_RUN_FUZZ_SUMMARY_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_PROJECT_FUZZING_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_PROJECT_FUZZ_SUMMARY_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const GET_CRASH_REPORT_TRANSACTIONS: database::Budget = database::Budget::of(1);

    type GetArtifactPayloadStream = ArtifactPayloadStream;

    async fn trigger_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RunsServiceTriggerRunRequest>,
    ) -> Result<tonic::Response<crate::proto::RunsServiceTriggerRunResponse>, tonic::Status> {
        let req = request.into_inner();
        let project_public_id = parse_uuid("project_public_id", &req.project_public_id)?;
        let trigger_event = match req.trigger_event.event {
            crate::grpc::whole::public::run_trigger_event_choice::Event::Push(()) => {
                database::types::RunTriggerEvent::Push
            },
            crate::grpc::whole::public::run_trigger_event_choice::Event::PullRequest(()) => {
                database::types::RunTriggerEvent::PullRequest
            },
            crate::grpc::whole::public::run_trigger_event_choice::Event::Manual(()) => {
                database::types::RunTriggerEvent::Manual
            },
            crate::grpc::whole::public::run_trigger_event_choice::Event::Schedule(()) => {
                database::types::RunTriggerEvent::Schedule
            },
            crate::grpc::whole::public::run_trigger_event_choice::Event::Idle(()) => {
                database::types::RunTriggerEvent::Idle
            },
        };
        let ref_name = req
            .ref_name
            .parse::<database::types::GitRefName>()
            .map_err(|error| tonic::Status::invalid_argument(format!("ref_name: {error}")))?;
        let head_sha = req
            .head_sha
            .parse::<database::types::Commit>()
            .map_err(|error| tonic::Status::invalid_argument(format!("head_sha: {error}")))?;
        let base_sha =
            req.base_sha
                .map(|raw| raw.parse::<database::types::Commit>())
                .transpose()
                .map_err(|error| tonic::Status::invalid_argument(format!("base_sha: {error}")))?;
        let pr_number = req
            .pr_number
            .map(|num| {
                i32::try_from(num).map_err(|_| "out of range".to_owned()).and_then(|v| {
                    database::types::PositiveInteger::try_from(v).map_err(|e| e.to_string())
                })
            })
            .transpose()
            .map_err(|error| tonic::Status::invalid_argument(format!("pr_number: {error}")))?;
        let actor = req
            .actor
            .parse::<database::types::GithubActor>()
            .map_err(|error| tonic::Status::invalid_argument(format!("actor: {error}")))?;
        let is_pr = trigger_event == database::types::RunTriggerEvent::PullRequest;
        if is_pr != pr_number.is_some() {
            return Err(tonic::Status::invalid_argument(
                "pr_number must be set if and only if trigger_event is pull_request",
            ));
        }
        if is_pr && base_sha.is_none() {
            return Err(tonic::Status::invalid_argument(
                "base_sha is required when trigger_event is pull_request",
            ));
        }
        if req.jobs.is_empty() {
            return Err(tonic::Status::invalid_argument("jobs must contain at least one job"));
        }
        if req.jobs.len() > usize::from(database::queries::runs::JOBS_PER_RUN_MAX) {
            return Err(tonic::Status::invalid_argument(format!(
                "jobs exceeds maximum of {}",
                database::queries::runs::JOBS_PER_RUN_MAX,
            )));
        }

        let mut seen_job_names = std::collections::BTreeSet::new();
        let mut jobs = Vec::with_capacity(req.jobs.len());
        for job in req.jobs {
            let name = job
                .name
                .parse::<database::types::JobName>()
                .map_err(|error| tonic::Status::invalid_argument(format!("jobs.name: {error}")))?;
            if !seen_job_names.insert(name.clone()) {
                return Err(tonic::Status::invalid_argument(
                    "jobs.name: duplicate job name in run",
                ));
            }
            let kind = match job.kind.kind {
                crate::grpc::whole::public::job_kind_choice::Kind::NixEval(()) => {
                    database::types::JobKind::NixEval
                },
                crate::grpc::whole::public::job_kind_choice::Kind::NixBuild(()) => {
                    database::types::JobKind::NixBuild
                },
                crate::grpc::whole::public::job_kind_choice::Kind::Step(()) => {
                    database::types::JobKind::Step
                },
                crate::grpc::whole::public::job_kind_choice::Kind::Fuzz(()) => {
                    database::types::JobKind::Fuzz
                },
                crate::grpc::whole::public::job_kind_choice::Kind::Mutation(()) => {
                    database::types::JobKind::Mutation
                },
            };
            let target_public_id = job
                .target_public_id
                .as_deref()
                .map(|raw| parse_uuid("jobs.target_public_id", raw))
                .transpose()?;
            if target_public_id.is_some() && !kind.is_batch() {
                return Err(tonic::Status::invalid_argument(
                    "jobs.target_public_id is only allowed for fuzz or mutation jobs",
                ));
            }
            if job.depends_on.len() > DEPENDS_ON_MAX {
                return Err(tonic::Status::invalid_argument(format!(
                    "jobs.depends_on exceeds maximum of {DEPENDS_ON_MAX}"
                )));
            }
            let mut seen_deps = std::collections::BTreeSet::new();
            for dep in &job.depends_on {
                let parsed_dep = dep.parse::<database::types::JobName>().map_err(|error| {
                    tonic::Status::invalid_argument(format!("jobs.depends_on: {error}"))
                })?;
                if parsed_dep == name {
                    return Err(tonic::Status::invalid_argument(
                        "jobs.depends_on must not reference itself",
                    ));
                }
                if !seen_deps.insert(parsed_dep) {
                    return Err(tonic::Status::invalid_argument(
                        "jobs.depends_on contains duplicate dependency",
                    ));
                }
            }
            validate_labels("jobs.required_labels", &job.required_labels)?;
            let required_arch = match job.required_arch.arch {
                crate::grpc::whole::public::worker_arch_choice::Arch::X8664(()) => {
                    database::types::WorkerArch::X86_64
                },
                crate::grpc::whole::public::worker_arch_choice::Arch::Aarch64(()) => {
                    database::types::WorkerArch::Aarch64
                },
                crate::grpc::whole::public::worker_arch_choice::Arch::I686(()) => {
                    database::types::WorkerArch::I686
                },
            };
            let spec_json: serde_json::Value = serde_json::from_str(&job.spec_json)
                .map_err(|error| tonic::Status::invalid_argument(format!("spec_json: {error}")))?;
            if !spec_json.is_object() {
                return Err(tonic::Status::invalid_argument("spec_json must be a JSON object"));
            }
            crate::grpc::validate_batch_dictionary(kind, &spec_json)?;
            let max_attempts_raw = i16::try_from(job.max_attempts.unwrap_or(1))
                .map_err(|_| tonic::Status::invalid_argument("max_attempts out of range"))?;
            if max_attempts_raw > JOB_MAX_ATTEMPTS_LIMIT {
                return Err(tonic::Status::invalid_argument(format!(
                    "max_attempts must be at most {JOB_MAX_ATTEMPTS_LIMIT}"
                )));
            }
            let max_attempts = database::types::PositiveSmallint::try_from(max_attempts_raw)
                .map_err(|error| {
                    tonic::Status::invalid_argument(format!("max_attempts: {error}"))
                })?;
            jobs.push(features::runs::TriggerJobSpec {
                name,
                kind,
                target_public_id,
                depends_on: job.depends_on,
                required_arch,
                required_labels: job.required_labels,
                spec_json,
                max_attempts,
            });
        }

        let trigger_request = features::runs::TriggerRunRequest {
            project_public_id,
            trigger_event,
            ref_name,
            head_sha,
            base_sha,
            pr_number,
            actor,
            jobs,
        };
        let span = tracing::info_span!(
            "trigger_run",
            run_id = tracing::field::Empty,
            job_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        let outcome = features::runs::trigger_run(&self.state.database, trigger_request)
            .instrument(span)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::runs::TriggerRunOutcome::Created { project_public_id, run, jobs } => {
                Ok(tonic::Response::new(crate::proto::RunsServiceTriggerRunResponse {
                    run: Some(proto_run(project_public_id, &run)),
                    jobs: jobs.iter().map(proto_job).collect(),
                }))
            },
            features::runs::TriggerRunOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
            features::runs::TriggerRunOutcome::ProjectDisabled => {
                Err(tonic::Status::failed_precondition("project is disabled"))
            },
            features::runs::TriggerRunOutcome::AppNotInstalled => {
                Err(tonic::Status::failed_precondition("GitHub App is not installed on project"))
            },
            features::runs::TriggerRunOutcome::TargetNotFound(target_id) => {
                Err(tonic::Status::not_found(format!("target {} not found", *target_id)))
            },
            features::runs::TriggerRunOutcome::TargetDisabled(target_id) => Err(
                tonic::Status::failed_precondition(format!("target {} is disabled", *target_id)),
            ),
            features::runs::TriggerRunOutcome::TargetKindMismatch(target_id) => {
                Err(tonic::Status::invalid_argument(format!(
                    "target {} kind does not match job kind",
                    *target_id,
                )))
            },
        }
    }

    async fn cancel_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RunsServiceCancelRunRequest>,
    ) -> Result<tonic::Response<crate::proto::RunsServiceCancelRunResponse>, tonic::Status> {
        let req = request.into_inner();
        let public_id = parse_uuid("public_id", &req.public_id)?;
        let reason = match req.reason.reason {
            crate::grpc::whole::public::run_cancel_reason_choice::Reason::UserRequested(()) => {
                database::types::RunCancelReason::UserRequested
            },
            crate::grpc::whole::public::run_cancel_reason_choice::Reason::Superseded(()) => {
                database::types::RunCancelReason::Superseded
            },
            crate::grpc::whole::public::run_cancel_reason_choice::Reason::Timeout(()) => {
                database::types::RunCancelReason::Timeout
            },
            crate::grpc::whole::public::run_cancel_reason_choice::Reason::Untrusted(()) => {
                database::types::RunCancelReason::Untrusted
            },
        };
        let span = tracing::info_span!(
            "cancel_run",
            run_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        let outcome = features::runs::cancel_run(&self.state.database, public_id, reason)
            .instrument(span)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::runs::CancelRunOutcome::Cancelled { project_public_id, run, jobs } => {
                Ok(tonic::Response::new(crate::proto::RunsServiceCancelRunResponse {
                    run: Some(proto_run(project_public_id, &run)),
                    jobs: jobs.iter().map(proto_job).collect(),
                }))
            },
            features::runs::CancelRunOutcome::AlreadyTerminal(run) => {
                Err(tonic::Status::failed_precondition(format!(
                    "run {} is already terminal ({:?})",
                    *run.public_id, run.state,
                )))
            },
            features::runs::CancelRunOutcome::NotFound => {
                Err(tonic::Status::not_found("run not found"))
            },
        }
    }

    async fn list_runs(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RunsServiceListRunsRequest>,
    ) -> Result<tonic::Response<crate::proto::RunsServiceListRunsResponse>, tonic::Status> {
        let req = request.into_inner();
        let project_public_id = req
            .project_public_id
            .as_deref()
            .map(|raw| parse_uuid("project_public_id", raw))
            .transpose()?;
        let state = req.state.map(|choice| match choice.state {
            crate::grpc::whole::public::run_state_choice::State::Pending(()) => {
                database::types::RunState::Pending
            },
            crate::grpc::whole::public::run_state_choice::State::Held(()) => {
                database::types::RunState::Held
            },
            crate::grpc::whole::public::run_state_choice::State::Waiting(()) => {
                database::types::RunState::Waiting
            },
            crate::grpc::whole::public::run_state_choice::State::Running(()) => {
                database::types::RunState::Running
            },
            crate::grpc::whole::public::run_state_choice::State::Succeeded(()) => {
                database::types::RunState::Succeeded
            },
            crate::grpc::whole::public::run_state_choice::State::Failed(()) => {
                database::types::RunState::Failed
            },
            crate::grpc::whole::public::run_state_choice::State::Cancelled(()) => {
                database::types::RunState::Cancelled
            },
        });
        let limit = parse_limit(req.limit, database::queries::runs::LIST_RUNS_LIMIT_MAX)?;
        let outcome =
            features::runs::list_runs(&self.state.database, project_public_id, state, limit)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::runs::ListRunsOutcome::Listed(runs) => {
                Ok(tonic::Response::new(crate::proto::RunsServiceListRunsResponse {
                    runs: runs
                        .iter()
                        .map(|(project_pid, run)| proto_run(*project_pid, run))
                        .collect(),
                }))
            },
            features::runs::ListRunsOutcome::ProjectNotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn get_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RunsServiceGetRunRequest>,
    ) -> Result<tonic::Response<crate::proto::RunsServiceGetRunResponse>, tonic::Status> {
        let req = request.into_inner();
        let public_id = parse_uuid("public_id", &req.public_id)?;
        let span = tracing::info_span!(
            "get_run",
            run_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        let outcome = features::runs::get_run(&self.state.database, public_id)
            .instrument(span)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::runs::GetRunOutcome::Found {
                project_public_id,
                run,
                jobs,
                wait_reasons,
                measured_sizes,
                expected_sizes,
                artifacts,
            } => {
                let job_public_ids: std::collections::BTreeMap<_, _> =
                    jobs.iter().map(|job| (job.id, job.public_id.to_string())).collect();
                Ok(tonic::Response::new(crate::proto::RunsServiceGetRunResponse {
                    run: Some(proto_run(project_public_id, &run)),
                    jobs: jobs
                        .iter()
                        .map(|job| {
                            let mut mapped = proto_job(job);
                            mapped.wait_reason = wait_reasons.get(&job.id).cloned();
                            mapped.measured_size = measured_sizes
                                .get(&job.id)
                                .copied()
                                .map(crate::grpc::ci::proto_job_resource_usage);
                            let expected = expected_sizes
                                .get(&(job.name.clone(), job.required_arch))
                                .copied()
                                .unwrap_or_else(
                                    database::queries::job_resources::JobExpectedSize::default_slot,
                                );
                            mapped.expected_size =
                                Some(crate::grpc::ci::proto_job_expected_size(expected));
                            mapped
                        })
                        .collect(),
                    artifacts: artifacts
                        .iter()
                        .map(|artifact| {
                            let job_pid =
                                job_public_ids.get(&artifact.job_id).map_or("", String::as_str);
                            proto_artifact(job_pid, artifact)
                        })
                        .collect(),
                }))
            },
            features::runs::GetRunOutcome::NotFound => {
                Err(tonic::Status::not_found("run not found"))
            },
        }
    }

    async fn list_artifacts(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListArtifactsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListArtifactsResponse>, tonic::Status> {
        let req = request.into_inner();
        let run_public_id = parse_uuid("run_public_id", &req.run_public_id)?;
        let kind = req.kind.map(|choice| match choice.kind {
            crate::grpc::whole::public::artifact_kind_choice::Kind::Crash(()) => {
                database::types::ArtifactKind::Crash
            },
            crate::grpc::whole::public::artifact_kind_choice::Kind::CorpusSummary(()) => {
                database::types::ArtifactKind::CorpusSummary
            },
            crate::grpc::whole::public::artifact_kind_choice::Kind::MutationReport(()) => {
                database::types::ArtifactKind::MutationReport
            },
            crate::grpc::whole::public::artifact_kind_choice::Kind::JunitReport(()) => {
                database::types::ArtifactKind::JunitReport
            },
            crate::grpc::whole::public::artifact_kind_choice::Kind::StepArtifact(()) => {
                database::types::ArtifactKind::StepArtifact
            },
        });
        let span = tracing::info_span!(
            "list_artifacts",
            run_id = tracing::field::Empty,
            project = tracing::field::Empty,
        );
        let outcome = features::runs::list_artifacts(
            &self.state.database,
            run_public_id,
            kind,
            req.unacknowledged_only,
        )
        .instrument(span)
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::runs::ListArtifactsOutcome::Listed { jobs, artifacts } => {
                let job_public_ids: std::collections::BTreeMap<_, _> =
                    jobs.iter().map(|job| (job.id, job.public_id.to_string())).collect();
                Ok(tonic::Response::new(crate::proto::ListArtifactsResponse {
                    artifacts: artifacts
                        .iter()
                        .map(|artifact| {
                            let job_pid =
                                job_public_ids.get(&artifact.job_id).map_or("", String::as_str);
                            proto_artifact(job_pid, artifact)
                        })
                        .collect(),
                }))
            },
            features::runs::ListArtifactsOutcome::RunNotFound => {
                Err(tonic::Status::not_found("run not found"))
            },
        }
    }

    async fn acknowledge_crash(
        &self,
        request: tonic::Request<crate::grpc::whole::public::AcknowledgeCrashRequest>,
    ) -> Result<tonic::Response<crate::proto::AcknowledgeCrashResponse>, tonic::Status> {
        let req = request.into_inner();
        let artifact_public_id = parse_uuid("artifact_public_id", &req.artifact_public_id)?;
        let span = tracing::info_span!("acknowledge_crash", job_id = tracing::field::Empty);
        let outcome = features::runs::acknowledge_crash_with_group(
            &self.state.database,
            artifact_public_id,
            req.acknowledge_matching_signature,
        )
        .instrument(span)
        .await
        .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::runs::AcknowledgeCrashOutcome::Acknowledged { job_public_id, artifact } => {
                Ok(tonic::Response::new(crate::proto::AcknowledgeCrashResponse {
                    artifact: Some(proto_artifact(&job_public_id.to_string(), &artifact)),
                }))
            },
            features::runs::AcknowledgeCrashOutcome::NotFound => {
                Err(tonic::Status::not_found("crash artifact not found"))
            },
        }
    }

    async fn get_artifact_payload(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetArtifactPayloadRequest>,
    ) -> Result<tonic::Response<Self::GetArtifactPayloadStream>, tonic::Status> {
        let req = request.into_inner();
        let artifact_public_id = parse_uuid("artifact_public_id", &req.artifact_public_id)?;
        let span = tracing::info_span!("get_artifact_payload", job_id = tracing::field::Empty);
        let outcome =
            features::runs::get_artifact_payload(&self.state.database, artifact_public_id)
                .instrument(span)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::runs::GetArtifactPayloadOutcome::Found {
                job_public_id,
                artifact,
                payload: Some(payload),
            } => Ok(tonic::Response::new(ArtifactPayloadStream {
                artifact: Some(proto_artifact(&job_public_id.to_string(), &artifact)),
                payload,
                offset: 0,
            })),
            features::runs::GetArtifactPayloadOutcome::Found { payload: None, .. } => {
                Err(tonic::Status::not_found("artifact payload is not stored"))
            },
            features::runs::GetArtifactPayloadOutcome::NotFound => {
                Err(tonic::Status::not_found("artifact not found"))
            },
        }
    }

    async fn list_mutation_jobs(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListMutationJobsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListMutationJobsResponse>, tonic::Status> {
        let scope = match request.into_inner().scope {
            crate::grpc::whole::public::list_mutation_jobs_request::Scope::ProjectId(id) => {
                features::mutants::Scope::Project(
                    database::types::ProjectId::try_from(id)
                        .map_err(|_| tonic::Status::invalid_argument("invalid project id"))?,
                )
            },
            crate::grpc::whole::public::list_mutation_jobs_request::Scope::RunId(id) => {
                features::mutants::Scope::Run(
                    database::types::RunId::try_from(id)
                        .map_err(|_| tonic::Status::invalid_argument("invalid run id"))?,
                )
            },
        };
        let jobs = features::mutants::list_jobs(&self.state.database, scope)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        Ok(tonic::Response::new(crate::proto::ListMutationJobsResponse {
            jobs: jobs
                .iter()
                .map(|job| {
                    let shard = features::mutants::job_shard(job);
                    let shard_index = shard.map(|value| {
                        u32::try_from(value.index().get()).unwrap_or_else(|_| {
                            unreachable!("MutationShardIndex is non-negative and fits in u32")
                        })
                    });
                    let shard_count = shard.map(|value| {
                        u32::try_from(value.count().get()).unwrap_or_else(|_| {
                            unreachable!("MutationShardCount is positive and fits in u32")
                        })
                    });
                    crate::proto::MutationJob {
                        job_id: *job.id,
                        run_id: *job.run_id,
                        target: job.spec_json["target"].as_str().unwrap_or(&job.name).to_owned(),
                        state: proto_job_state(job.state),
                        shard_index,
                        shard_count,
                        tool: Some(proto_mutation_tool(features::mutants::job_tool(job))),
                    }
                })
                .collect(),
        }))
    }

    async fn get_mutation_report(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetMutationReportRequest>,
    ) -> Result<tonic::Response<crate::proto::GetMutationReportResponse>, tonic::Status> {
        const PAGE_BYTES_MAX: usize = 2 * 1024 * 1024;
        const PAGE_ENTRIES_MAX: usize = 100;
        const CLUSTERS_PER_BUCKET_MAX: usize = 64;
        const CLUSTER_MUTANTS_MAX: usize = 50;
        const ACTIONABLE_CLUSTER_BYTES_MAX: usize = 768 * 1024;
        const COSMETIC_CLUSTER_BYTES_MAX: usize = 256 * 1024;
        let req = request.into_inner();
        let job_id = database::types::JobId::try_from(req.job_id)
            .map_err(|_| tonic::Status::invalid_argument("invalid job id"))?;
        let features::mutants::GetReportOutcome::Found(report) =
            features::mutants::get_report(&self.state.database, job_id)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
        else {
            return Err(tonic::Status::not_found("mutation report unavailable"));
        };
        let mut survivors = Vec::new();
        let mut bytes = 0;
        let mut next_offset = None;
        let start = usize::try_from(req.offset)
            .map_err(|_| tonic::Status::invalid_argument("invalid offset"))?;
        for mutant in report.survivors.iter().skip(start) {
            let file = mutant.file.to_string();
            let package = features::mutants::infer_package(mutant.package.as_deref(), &file);
            let kind = features::mutants::infer_mutant_kind(mutant);
            let cosmetic_reason =
                features::mutants::classify_cosmetic(mutant).map(|r| r.label().to_owned());
            let exclusion =
                features::mutants::build_mutant_exclusions_for_tool(report.tool, mutant);
            let mut entry = crate::proto::SurvivingMutant {
                file,
                line: mutant.line(),
                column: mutant.column(),
                function_name: mutant.function_name.clone(),
                replacement: mutant.replacement.clone(),
                diff: mutant.diff.clone(),
                newly_missed: report
                    .comparison
                    .as_ref()
                    .is_some_and(|comparison| comparison.newly_missed.contains(&mutant.key())),
                package: Some(package),
                kind: Some(kind),
                cosmetic_reason,
                exclude_re: exclusion.as_ref().map(|item| item.exclude_re.clone()),
                mutants_toml_snippet: exclusion.map(|item| item.mutants_toml),
            };
            if prost::Message::encoded_len(&entry) > PAGE_BYTES_MAX {
                entry.diff = None;
            }
            bytes += prost::Message::encoded_len(&entry);
            if bytes > PAGE_BYTES_MAX || survivors.len() >= PAGE_ENTRIES_MAX {
                if survivors.is_empty() {
                    return Err(tonic::Status::resource_exhausted("mutation diff too large"));
                }
                next_offset = Some(
                    u32::try_from(start + survivors.len())
                        .unwrap_or_else(|_| unreachable!("offset bounded by OUTCOMES_MAX")),
                );
                break;
            }
            survivors.push(entry);
        }
        let (actionable_clusters, cosmetic_clusters) = if start == 0 {
            let mut actionable_budget = ACTIONABLE_CLUSTER_BYTES_MAX;
            let actionable = encode_mutant_clusters(
                &report.clusters.actionable,
                CLUSTERS_PER_BUCKET_MAX,
                CLUSTER_MUTANTS_MAX,
                &mut actionable_budget,
            );
            let mut cosmetic_budget = COSMETIC_CLUSTER_BYTES_MAX.saturating_add(actionable_budget);
            let cosmetic = encode_mutant_clusters(
                &report.clusters.cosmetic,
                CLUSTERS_PER_BUCKET_MAX,
                CLUSTER_MUTANTS_MAX,
                &mut cosmetic_budget,
            );
            (actionable, cosmetic)
        } else {
            (Vec::new(), Vec::new())
        };
        Ok(tonic::Response::new(crate::proto::GetMutationReportResponse {
            caught: report.caught,
            missed: report.missed,
            timeout: report.timeout,
            unviable: report.unviable,
            total: report.total,
            previous_run_id: report.comparison.as_ref().map(|comparison| *comparison.run_id),
            newly_missed: report.comparison.map_or(0, |comparison| {
                u64::try_from(comparison.newly_missed.len())
                    .unwrap_or_else(|_| unreachable!("count bounded by OUTCOMES_MAX"))
            }),
            survivors,
            survivors_truncated: Some(report.survivors_truncated),
            next_offset,
            actionable_clusters,
            cosmetic_clusters,
            actionable_survivors: u64::from(report.clusters.actionable_survivor_count),
            cosmetic_survivors: u64::from(report.clusters.cosmetic_survivor_count),
            tool: Some(proto_mutation_tool(report.tool)),
        }))
    }

    async fn get_run_fuzz_summary(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetRunFuzzSummaryRequest>,
    ) -> Result<tonic::Response<crate::proto::GetRunFuzzSummaryResponse>, tonic::Status> {
        let req = request.into_inner();
        let run_id = database::types::RunId::try_from(req.run_id)
            .map_err(|_| tonic::Status::invalid_argument("run_id must be positive"))?;
        let outcome = features::fuzz::get_run_fuzz_summary(&self.state.database, run_id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::fuzz::GetRunFuzzSummaryOutcome::Found(jobs) => {
                Ok(tonic::Response::new(crate::proto::GetRunFuzzSummaryResponse {
                    jobs: jobs
                        .iter()
                        .map(|job| crate::proto::FuzzJobSummary {
                            job_id: *job.job_id,
                            job_public_id: job.job_public_id.to_string(),
                            job_name: job.job_name.clone(),
                            target_name: job.target_name.clone(),
                            state: proto_job_state(job.state),
                            metrics: Some(proto_fuzz_metrics(&job.metrics)),
                            previous: job.previous.as_ref().map(proto_previous_fuzz_run),
                            crashes: job.crashes.iter().map(proto_fuzz_job_crash_ref).collect(),
                        })
                        .collect(),
                }))
            },
            features::fuzz::GetRunFuzzSummaryOutcome::NotFound => {
                Err(tonic::Status::not_found("run not found"))
            },
        }
    }

    async fn get_project_fuzzing(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetProjectFuzzingRequest>,
    ) -> Result<tonic::Response<crate::proto::GetProjectFuzzingResponse>, tonic::Status> {
        let req = request.into_inner();
        let lookup = match req.lookup {
            crate::grpc::whole::public::get_project_fuzzing_request::Lookup::PublicId(raw) => {
                features::fuzz::ProjectLookup::PublicId(parse_uuid("public_id", &raw)?)
            },
            crate::grpc::whole::public::get_project_fuzzing_request::Lookup::Slug(raw) => {
                let slug = raw
                    .parse::<database::types::ProjectSlug>()
                    .map_err(|error| tonic::Status::invalid_argument(format!("slug: {error}")))?;
                features::fuzz::ProjectLookup::Slug(slug)
            },
        };
        let outcome = features::fuzz::get_project_fuzzing(&self.state.database, lookup)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::fuzz::GetProjectFuzzingOutcome::Found {
                project,
                targets,
                unacknowledged_crashes,
                acknowledged_crashes,
            } => {
                let project_public_id = project.public_id;
                Ok(tonic::Response::new(crate::proto::GetProjectFuzzingResponse {
                    project: Some(proto_project(&project, &self.state.indexes)),
                    targets: targets
                        .iter()
                        .map(|summary| crate::proto::FuzzTargetSummary {
                            target: Some(proto_target(
                                project_public_id,
                                &summary.target,
                                Some(&summary.admissibility),
                            )),
                            last_run: summary.last_run.as_ref().map(|last| {
                                crate::proto::TargetLastRun {
                                    run_id: *last.run_id,
                                    run_public_id: last.run_public_id.to_string(),
                                    job_id: *last.job_id,
                                    job_public_id: last.job_public_id.to_string(),
                                    head_sha: last.head_sha.clone(),
                                    state: proto_job_state(last.state),
                                    created_at: Some(crate::grpc::timestamp(last.created_at)),
                                    started_at: last.started_at.map(crate::grpc::timestamp),
                                    finished_at: last.finished_at.map(crate::grpc::timestamp),
                                    metrics: Some(proto_fuzz_metrics(&last.metrics)),
                                    previous: last.previous.as_ref().map(proto_previous_fuzz_run),
                                }
                            }),
                        })
                        .collect(),
                    unacknowledged_crashes: unacknowledged_crashes
                        .iter()
                        .map(proto_crash_group)
                        .collect(),
                    acknowledged_crashes: acknowledged_crashes
                        .iter()
                        .map(proto_crash_group)
                        .collect(),
                }))
            },
            features::fuzz::GetProjectFuzzingOutcome::NotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn get_project_fuzz_summary(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetProjectFuzzSummaryRequest>,
    ) -> Result<tonic::Response<crate::proto::GetProjectFuzzSummaryResponse>, tonic::Status> {
        let req = request.into_inner();
        let lookup = match req.lookup {
            crate::grpc::whole::public::get_project_fuzz_summary_request::Lookup::PublicId(raw) => {
                features::fuzz::ProjectLookup::PublicId(parse_uuid("public_id", &raw)?)
            },
            crate::grpc::whole::public::get_project_fuzz_summary_request::Lookup::Slug(raw) => {
                let slug = raw
                    .parse::<database::types::ProjectSlug>()
                    .map_err(|error| tonic::Status::invalid_argument(format!("slug: {error}")))?;
                features::fuzz::ProjectLookup::Slug(slug)
            },
        };
        let outcome = features::fuzz::get_project_fuzz_summary(&self.state.database, lookup)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::fuzz::GetProjectFuzzSummaryOutcome::Found {
                project,
                fuzz_target_count,
                unacknowledged_crash_group_count,
            } => Ok(tonic::Response::new(crate::proto::GetProjectFuzzSummaryResponse {
                project: Some(proto_project(&project, &self.state.indexes)),
                fuzz_target_count,
                unacknowledged_crash_group_count,
            })),
            features::fuzz::GetProjectFuzzSummaryOutcome::NotFound => {
                Err(tonic::Status::not_found("project not found"))
            },
        }
    }

    async fn get_crash_report(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetCrashReportRequest>,
    ) -> Result<tonic::Response<crate::proto::GetCrashReportResponse>, tonic::Status> {
        let req = request.into_inner();
        let artifact_public_id = parse_uuid("artifact_public_id", &req.artifact_public_id)?;
        let outcome = features::fuzz::get_crash_report(&self.state.database, artifact_public_id)
            .await
            .map_err(|error| crate::grpc::database_status(&error))?;
        match outcome {
            features::fuzz::GetCrashReportOutcome::Found(report) => {
                let job_public_id = report.job_public_id.to_string();
                let payload_preview = report.payload_preview.as_ref().map(|preview| {
                    crate::proto::CrashPayloadPreview {
                        hex_dump: preview.hex_dump().to_owned(),
                        base64: preview.base64().to_owned(),
                        shown_bytes: preview.shown_bytes(),
                    }
                });
                Ok(tonic::Response::new(crate::proto::GetCrashReportResponse {
                    project: Some(proto_project(&report.project, &self.state.indexes)),
                    artifact: Some(proto_artifact(&job_public_id, &report.artifact)),
                    run_id: *report.run_id,
                    run_public_id: report.run_public_id.to_string(),
                    job_id: *report.job_id,
                    job_public_id,
                    target_name: report.target_name,
                    commit_sha: report.commit_sha,
                    commit_url: report.commit_url,
                    kind: proto_crash_kind(report.kind),
                    filename: report.filename,
                    sha256_hex: report.sha256_hex,
                    signature: report.signature,
                    error_summary: report.error_summary,
                    stack_lines: report.stack_lines,
                    reproducer_command: report.reproducer_command,
                    inline_reproducer_script: report.inline_reproducer_script,
                    regression_test: report.regression_test,
                    payload_preview,
                    group_acknowledged_at: report.group_acknowledged_at.map(crate::grpc::timestamp),
                    occurrences: report.occurrences.iter().map(proto_crash_occurrence).collect(),
                    total_occurrence_count: report.total_occurrence_count.get(),
                }))
            },
            features::fuzz::GetCrashReportOutcome::NotFound => {
                Err(tonic::Status::not_found("crash artifact not found"))
            },
        }
    }
}

fn proto_mutation_tool(tool: project_config::MutationTool) -> i32 {
    match tool {
        project_config::MutationTool::CargoMutants => {
            crate::proto::MutationTool::CargoMutants.into()
        },
        project_config::MutationTool::Stryker => crate::proto::MutationTool::Stryker.into(),
    }
}

fn proto_mutation_priority_tier(tier: features::mutants::PriorityTier) -> i32 {
    match tier {
        features::mutants::PriorityTier::Standard => {
            crate::proto::MutationPriorityTier::Standard.into()
        },
        features::mutants::PriorityTier::Core => crate::proto::MutationPriorityTier::Core.into(),
        features::mutants::PriorityTier::Security => {
            crate::proto::MutationPriorityTier::Security.into()
        },
        features::mutants::PriorityTier::Configured => {
            crate::proto::MutationPriorityTier::Configured.into()
        },
    }
}

fn encode_mutant_clusters(
    clusters: &[features::mutants::SurvivorCluster],
    clusters_max: usize,
    mutants_per_cluster_max: usize,
    budget_bytes: &mut usize,
) -> Vec<crate::proto::SurvivingMutantCluster> {
    let mut encoded = Vec::with_capacity(clusters.len().min(clusters_max));
    for cluster in clusters.iter().take(clusters_max) {
        let mut mutants = Vec::with_capacity(cluster.mutants.len().min(mutants_per_cluster_max));
        for item in cluster.mutants.iter().take(mutants_per_cluster_max) {
            mutants.push(crate::proto::SurvivingMutant {
                file: item.mutant.file.to_string(),
                line: item.mutant.line(),
                column: item.mutant.column(),
                function_name: item.mutant.function_name.clone(),
                replacement: item.mutant.replacement.clone(),
                diff: item.mutant.diff.clone(),
                newly_missed: item.newly_missed,
                package: Some(cluster.package.clone()),
                kind: Some(item.kind.clone()),
                cosmetic_reason: item.cosmetic_reason.map(|reason| reason.label().to_owned()),
                exclude_re: item.exclusion.as_ref().map(|value| value.exclude_re.clone()),
                mutants_toml_snippet: item
                    .exclusion
                    .as_ref()
                    .map(|value| value.mutants_toml.clone()),
            });
        }
        let mut proto_cluster = crate::proto::SurvivingMutantCluster {
            package: cluster.package.clone(),
            file: cluster.file.clone(),
            function_name: cluster.function_name.clone(),
            survivor_count: cluster.survivor_count,
            newly_missed_count: cluster.newly_missed_count,
            priority_tier: proto_mutation_priority_tier(cluster.priority_tier),
            priority_score: cluster.priority_score,
            cosmetic: cluster.is_cosmetic(),
            cosmetic_reasons: cluster
                .cosmetic_reasons()
                .iter()
                .map(|reason| reason.label().to_owned())
                .collect(),
            mutant_kinds: cluster
                .mutant_kinds
                .iter()
                .map(|entry| crate::proto::MutantKindCount {
                    kind: entry.kind.clone(),
                    count: entry.count,
                })
                .collect(),
            sample_diffs: cluster.sample_diffs.clone(),
            exclusion: cluster.exclusion.as_ref().map(|value| {
                crate::proto::MutationExclusionHelper {
                    exclude_re: value.exclude_re.clone(),
                    mutants_toml_snippet: value.mutants_toml.clone(),
                    skip_attribute_snippet: value.skip_attribute.clone(),
                }
            }),
            mutants,
        };
        let mut size = prost::Message::encoded_len(&proto_cluster);
        if size > *budget_bytes {
            proto_cluster.sample_diffs.clear();
            for item in &mut proto_cluster.mutants {
                item.diff = None;
            }
            size = prost::Message::encoded_len(&proto_cluster);
        }
        if size > *budget_bytes {
            break;
        }
        *budget_bytes -= size;
        encoded.push(proto_cluster);
    }
    assert!(encoded.len() <= clusters_max);
    encoded
}

#[cfg(test)]
mod tests {
    #[test]
    fn proto_target_admissibility_maps_garimpo_mutants_inadmissible_against_2000m_1536mi_lane() {
        let workers = [database::queries::ci_workers::ActiveBatchLaneWorker {
            name: database::types::WorkerName::try_from("homelab-2".to_owned()).unwrap(),
            lane: database::types::ci::BatchLaneCapacity {
                max_cpu_millicores: database::types::PositiveInteger::try_from(2000).unwrap(),
                max_memory_mib: database::types::PositiveInteger::try_from(1536).unwrap(),
            },
        }];
        let admissibility = features::batch::evaluate_target_admissibility(
            features::batch::BatchTargetResources {
                name: "garimpo-mutants",
                kind: database::types::BatchKind::Mutation,
                resources: features::batch::BatchResourceRequest {
                    cpu_millicores: database::types::PositiveInteger::try_from(8000).unwrap(),
                    memory_mib: database::types::PositiveInteger::try_from(4096).unwrap(),
                },
            },
            &database::queries::ci_workers::ActiveBatchFleet {
                lane_workers: workers.to_vec(),
                truncated: false,
            },
            &[],
        );
        let proto = super::proto_target_admissibility(&admissibility);
        assert_eq!(proto.status, i32::from(crate::proto::TargetAdmissibilityStatus::Inadmissible));
        let reason = proto.reason.as_deref().unwrap();
        assert!(reason.contains("garimpo-mutants"), "unexpected reason: {reason}");
        assert!(reason.contains("2000m CPU"), "unexpected reason: {reason}");
        assert!(reason.contains("1536 MiB memory"), "unexpected reason: {reason}");

        let ok = super::proto_target_admissibility(
            &features::batch::BatchTargetAdmissibility::Admissible,
        );
        assert_eq!(ok.status, i32::from(crate::proto::TargetAdmissibilityStatus::Admissible));
        assert_eq!(ok.reason, None);

        let unknown =
            super::proto_target_admissibility(&features::batch::BatchTargetAdmissibility::Unknown);
        assert_eq!(unknown.status, i32::from(crate::proto::TargetAdmissibilityStatus::Unknown));
        assert_eq!(unknown.reason, None);
    }
}
