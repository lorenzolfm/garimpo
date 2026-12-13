pub mod admin;
mod ci;
mod domain;
mod whole;

struct Ci {
    state: crate::state::AppState,
}

fn timestamp(at: time::OffsetDateTime) -> prost_types::Timestamp {
    prost_types::Timestamp {
        seconds: at.unix_timestamp(),
        nanos: i32::try_from(at.nanosecond()).unwrap_or(0),
    }
}

fn machine_proto(machine: features::ci::MachineSummary) -> crate::proto::Machine {
    crate::proto::Machine {
        id: machine.public_id.to_string(),
        name: machine.name,
        os: machine.os,
        arch: machine.arch,
        nix_system: machine.nix_system,
        cpu_cores: machine.cpu_cores,
        online: machine.online,
        last_heartbeat_at: Some(timestamp(machine.last_heartbeat_at)),
        created_at: Some(timestamp(machine.created_at)),
    }
}

fn project_proto(
    project: database::queries::ci_fleet_projects::Project,
) -> crate::proto::FleetProject {
    crate::proto::FleetProject {
        id: project.public_id.to_string(),
        name: project.name,
        repo_url: project.repo_url,
        default_branch: project.default_branch,
        target_nix_system: project.target_nix_system,
        created_at: Some(timestamp(project.created_at)),
    }
}

fn run_proto(run: features::ci::RunSummary) -> crate::proto::FleetRun {
    crate::proto::FleetRun {
        id: run.public_id.to_string(),
        project_id: run.project_public_id.to_string(),
        project_name: run.project_name,
        machine_id: run.machine_public_id.map_or_else(String::new, |id| id.to_string()),
        machine_name: run.machine_name.unwrap_or_default(),
        git_ref: run.git_ref,
        job_type: run.job_type.as_str().to_owned(),
        target_nix_system: run.target_nix_system,
        status: run.status.as_str().to_owned(),
        exit_code: run.exit_code,
        log_tail: run.log_tail,
        created_at: Some(timestamp(run.created_at)),
        started_at: run.started_at.map(timestamp),
        finished_at: run.finished_at.map(timestamp),
    }
}

fn bearer_token(metadata: &tonic::metadata::MetadataMap) -> Option<&str> {
    metadata
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.strip_prefix(crate::grpc::admin::BEARER))
}

fn admin_token(
    metadata: &tonic::metadata::MetadataMap,
) -> Result<features::admin_sessions::Token, tonic::Status> {
    bearer_token(metadata)
        .and_then(|raw| features::admin_sessions::Token::from_text(raw).ok())
        .ok_or_else(|| tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION))
}

fn worker_token(metadata: &tonic::metadata::MetadataMap) -> Result<String, tonic::Status> {
    bearer_token(metadata)
        .filter(|raw| !raw.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| tonic::Status::unauthenticated("worker credential required"))
}

fn parse_uuidv7(field: &str, text: &str) -> Result<database::types::Uuidv7, tonic::Status> {
    text.parse::<database::types::Uuidv7>()
        .map_err(|error| tonic::Status::invalid_argument(format!("{field}: {error}")))
}

fn ci_status(error: &features::ci::Error) -> tonic::Status {
    match error {
        features::ci::Error::Database(error) => database_status(error),
        features::ci::Error::Seal(_) | features::ci::Error::NoRandomness(_) => {
            tracing::error!(%error, "ci request failed");
            tonic::Status::internal("the request failed")
        },
        features::ci::Error::Unauthenticated => {
            tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION)
        },
        features::ci::Error::MustChangePassword => {
            tonic::Status::permission_denied(crate::grpc::admin::MUST_CHANGE)
        },
        features::ci::Error::PermissionDenied(reason) => tonic::Status::permission_denied(*reason),
        features::ci::Error::InvalidArgument { field, message } => {
            tonic::Status::invalid_argument(format!("{field}: {message}"))
        },
        features::ci::Error::NotFound { entity } => {
            tonic::Status::not_found(format!("{entity} not found"))
        },
        features::ci::Error::AlreadyExists { entity } => {
            tonic::Status::already_exists(format!("{entity} already exists"))
        },
        features::ci::Error::InvalidPairingToken => {
            tonic::Status::unauthenticated("pairing token is invalid, expired, or already used")
        },
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::GarimpoService for Ci {
    const PING_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const GET_OVERVIEW_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const ISSUE_PAIRING_TOKEN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const REGISTER_MACHINE_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const MACHINE_HEARTBEAT_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_MACHINES_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const REGISTER_PROJECT_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_FLEET_PROJECTS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const DISPATCH_RUN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const LIST_FLEET_RUNS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const CLAIM_RUN_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const REPORT_RUN_OUTCOME_TRANSACTIONS: database::Budget = database::Budget::of(1);

    async fn ping(
        &self,
        _: tonic::Request<crate::grpc::whole::public::PingRequest>,
    ) -> Result<tonic::Response<crate::proto::PingResponse>, tonic::Status> {
        Ok(tonic::Response::new(crate::proto::PingResponse {
            message: features::ping::ping().to_owned(),
        }))
    }

    async fn get_overview(
        &self,
        _: tonic::Request<crate::grpc::whole::public::GetOverviewRequest>,
    ) -> Result<tonic::Response<crate::proto::GetOverviewResponse>, tonic::Status> {
        let overview = features::ci::get_overview(&self.state.database)
            .await
            .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::GetOverviewResponse {
            server_time: Some(timestamp(overview.server_time)),
            machines: overview.machines.into_iter().map(machine_proto).collect(),
            projects: overview.projects.into_iter().map(project_proto).collect(),
            runs: overview.runs.into_iter().map(run_proto).collect(),
        }))
    }

    async fn issue_pairing_token(
        &self,
        request: tonic::Request<crate::grpc::whole::public::IssuePairingTokenRequest>,
    ) -> Result<tonic::Response<crate::proto::IssuePairingTokenResponse>, tonic::Status> {
        let token = admin_token(request.metadata())?;
        let label = request.into_inner().label;
        let created = features::ci::create_pairing_token(
            &self.state.database,
            &*self.state.cipher,
            &self.state.indexes,
            &token,
            &label,
        )
        .await
        .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::IssuePairingTokenResponse {
            token: created.token.as_str().to_owned(),
            expires_at: Some(timestamp(created.expires_at)),
        }))
    }

    async fn register_machine(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RegisterMachineRequest>,
    ) -> Result<tonic::Response<crate::proto::RegisterMachineResponse>, tonic::Status> {
        let crate::grpc::whole::public::RegisterMachineRequest {
            pairing_token,
            name,
            os,
            arch,
            nix_system,
            cpu_cores,
        } = request.into_inner();
        let registered = features::ci::register_machine(
            &self.state.database,
            &*self.state.cipher,
            &self.state.indexes,
            &pairing_token,
            &name,
            &os,
            &arch,
            &nix_system,
            cpu_cores,
        )
        .await
        .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::RegisterMachineResponse {
            machine: Some(machine_proto(registered.machine)),
            worker_credential: registered.worker_credential.as_str().to_owned(),
        }))
    }

    async fn machine_heartbeat(
        &self,
        request: tonic::Request<crate::grpc::whole::public::MachineHeartbeatRequest>,
    ) -> Result<tonic::Response<crate::proto::MachineHeartbeatResponse>, tonic::Status> {
        let credential = worker_token(request.metadata())?;
        let body = request.into_inner();
        let machine = features::ci::heartbeat(
            &self.state.database,
            &self.state.indexes,
            &credential,
            &body.os,
            &body.arch,
            &body.nix_system,
            body.cpu_cores,
        )
        .await
        .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::MachineHeartbeatResponse {
            machine: Some(machine_proto(machine)),
        }))
    }

    async fn list_machines(
        &self,
        _: tonic::Request<crate::grpc::whole::public::ListMachinesRequest>,
    ) -> Result<tonic::Response<crate::proto::ListMachinesResponse>, tonic::Status> {
        let machines = features::ci::list_machines(&self.state.database)
            .await
            .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::ListMachinesResponse {
            machines: machines.into_iter().map(machine_proto).collect(),
        }))
    }

    async fn register_project(
        &self,
        request: tonic::Request<crate::grpc::whole::public::RegisterProjectRequest>,
    ) -> Result<tonic::Response<crate::proto::RegisterProjectResponse>, tonic::Status> {
        let token = admin_token(request.metadata())?;
        let crate::grpc::whole::public::RegisterProjectRequest {
            name,
            repo_url,
            default_branch,
            target_nix_system,
        } = request.into_inner();
        let project = features::ci::register_project(
            &self.state.database,
            &token,
            &name,
            &repo_url,
            &default_branch,
            &target_nix_system,
        )
        .await
        .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::RegisterProjectResponse {
            project: Some(project_proto(project)),
        }))
    }

    async fn list_fleet_projects(
        &self,
        _: tonic::Request<crate::grpc::whole::public::ListFleetProjectsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListFleetProjectsResponse>, tonic::Status> {
        let projects = features::ci::list_projects(&self.state.database)
            .await
            .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::ListFleetProjectsResponse {
            projects: projects.into_iter().map(project_proto).collect(),
        }))
    }

    async fn dispatch_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::DispatchRunRequest>,
    ) -> Result<tonic::Response<crate::proto::DispatchRunResponse>, tonic::Status> {
        let token = admin_token(request.metadata())?;
        let crate::grpc::whole::public::DispatchRunRequest { project_id, git_ref, job_type } =
            request.into_inner();
        let project_public_id = parse_uuidv7("project_id", &project_id)?;
        let Some(job_type) = database::queries::ci_fleet_runs::JobType::parse(job_type.trim())
        else {
            return Err(tonic::Status::invalid_argument(
                "job_type: must be nix_build, cargo_test, fuzz, or mutants",
            ));
        };
        let run = features::ci::dispatch_run(
            &self.state.database,
            &token,
            project_public_id,
            &git_ref,
            job_type,
        )
        .await
        .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::DispatchRunResponse { run: Some(run_proto(run)) }))
    }

    async fn list_fleet_runs(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ListFleetRunsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListFleetRunsResponse>, tonic::Status> {
        let crate::grpc::whole::public::ListFleetRunsRequest { project_id, status } =
            request.into_inner();
        let project_public_id = project_id
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .map(|text| parse_uuidv7("project_id", text))
            .transpose()?;
        let parsed_status = match status.as_deref().filter(|text| !text.trim().is_empty()) {
            None => None,
            Some(text) => {
                Some(database::queries::ci_fleet_runs::RunStatus::parse(text.trim()).ok_or_else(
                    || {
                        tonic::Status::invalid_argument(
                            "status: must be queued, running, succeeded, or failed",
                        )
                    },
                )?)
            },
        };
        let runs = features::ci::list_runs(&self.state.database, project_public_id, parsed_status)
            .await
            .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::ListFleetRunsResponse {
            runs: runs.into_iter().map(run_proto).collect(),
        }))
    }

    async fn claim_run(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ClaimRunRequest>,
    ) -> Result<tonic::Response<crate::proto::ClaimRunResponse>, tonic::Status> {
        let credential = worker_token(request.metadata())?;
        let outcome =
            features::ci::claim_run(&self.state.database, &self.state.indexes, &credential)
                .await
                .map_err(|err| ci_status(&err))?;
        let claimed = match outcome {
            features::ci::ClaimRunOutcome::Claimed(item) => Some(crate::proto::ClaimedRun {
                run: Some(run_proto(item.run)),
                repo_url: item.repo_url,
            }),
            features::ci::ClaimRunOutcome::NoneAvailable => None,
        };
        Ok(tonic::Response::new(crate::proto::ClaimRunResponse { claimed }))
    }

    async fn report_run_outcome(
        &self,
        request: tonic::Request<crate::grpc::whole::public::ReportRunOutcomeRequest>,
    ) -> Result<tonic::Response<crate::proto::ReportRunOutcomeResponse>, tonic::Status> {
        let credential = worker_token(request.metadata())?;
        let crate::grpc::whole::public::ReportRunOutcomeRequest {
            run_id,
            status,
            exit_code,
            log_tail,
        } = request.into_inner();
        let run_public_id = parse_uuidv7("run_id", &run_id)?;
        let Some(status) = database::queries::ci_fleet_runs::RunStatus::parse(status.trim()) else {
            return Err(tonic::Status::invalid_argument(
                "status: must be running, succeeded, or failed",
            ));
        };
        let run = features::ci::report_run_outcome(
            &self.state.database,
            &self.state.indexes,
            &credential,
            run_public_id,
            status,
            exit_code,
            &log_tail,
        )
        .await
        .map_err(|err| ci_status(&err))?;
        Ok(tonic::Response::new(crate::proto::ReportRunOutcomeResponse {
            run: Some(run_proto(run)),
        }))
    }
}

impl From<crate::parse::FieldError> for tonic::Status {
    fn from(error: crate::parse::FieldError) -> Self {
        Self::invalid_argument(error.to_string())
    }
}

fn database_status(error: &database::Error) -> tonic::Status {
    tracing::error!(%error, "database error");
    let failure = crate::failure::DatabaseFailure::classify(error);
    let message = failure.message();
    match failure {
        crate::failure::DatabaseFailure::Unavailable => tonic::Status::unavailable(message),
        crate::failure::DatabaseFailure::Conflicted => tonic::Status::aborted(message),
        crate::failure::DatabaseFailure::CommitUnknown => tonic::Status::unknown(message),
        crate::failure::DatabaseFailure::Internal => tonic::Status::internal(message),
    }
}

#[must_use]
pub fn routes(state: crate::state::AppState) -> tonic::service::Routes {
    let worker = crate::grpc::ci::WorkerGrpc::new(state.clone());
    let control = crate::grpc::ci::ControlGrpc::new(state.clone());
    let projects = crate::grpc::domain::Projects { state: state.clone() };
    let runs = crate::grpc::domain::Runs { state: state.clone() };
    crate::grpc::whole::public::routes(Ci { state }, control, worker, projects, runs)
}

#[cfg(test)]
mod tests {
    fn refused(kind: diesel::result::DatabaseErrorKind) -> diesel::result::Error {
        diesel::result::Error::DatabaseError(kind, Box::new("refused on table crons".to_owned()))
    }

    #[test]
    fn a_database_error_is_a_code_for_what_the_client_can_do_and_says_no_more() {
        let cases = [
            (
                database::Error::Pool(database::PoolError::Timeout(
                    deadpool::managed::TimeoutType::Wait,
                )),
                tonic::Code::Unavailable,
            ),
            (
                database::Error::Query(refused(
                    diesel::result::DatabaseErrorKind::SerializationFailure,
                )),
                tonic::Code::Aborted,
            ),
            (
                database::Error::Aborted(diesel::result::DatabaseErrorKind::SerializationFailure),
                tonic::Code::Aborted,
            ),
            (
                database::Error::CommitUnknown(refused(
                    diesel::result::DatabaseErrorKind::UniqueViolation,
                )),
                tonic::Code::Unknown,
            ),
            (
                database::Error::Query(refused(diesel::result::DatabaseErrorKind::UniqueViolation)),
                tonic::Code::Internal,
            ),
            (
                database::Error::Aborted(diesel::result::DatabaseErrorKind::UniqueViolation),
                tonic::Code::Internal,
            ),
            (
                database::Error::RowCount { expected: 1..=1, found: database::Found::Exactly(0) },
                tonic::Code::Internal,
            ),
            (
                database::Error::RowCount { expected: 0..=1, found: database::Found::PastMax },
                tonic::Code::Internal,
            ),
        ];

        for (error, code) in cases {
            let status = crate::grpc::database_status(&error);

            assert_eq!(status.code(), code, "{error}");
            assert!(!status.message().contains("crons"), "{error}: {}", status.message());
            assert!(status.details().is_empty(), "{error}");
        }
    }
}
