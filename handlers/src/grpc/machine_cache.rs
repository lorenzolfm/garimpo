const UPLOADS_MAX: usize = 4;

const _: () = assert!(UPLOADS_MAX > 0);

pub(crate) struct MachineCache {
    state: crate::state::AppState,
    uploads: tokio::sync::Semaphore,
    stop: stop::Stop,
}

impl MachineCache {
    pub(crate) const fn new(state: crate::state::AppState, stop: stop::Stop) -> Self {
        Self { state, uploads: tokio::sync::Semaphore::const_new(UPLOADS_MAX), stop }
    }

    fn nar_writer(
        &self,
    ) -> Result<std::sync::Arc<dyn features::nix_cache::NarWriter>, tonic::Status> {
        self.state.nar_writer.as_ref().map(std::sync::Arc::clone).ok_or_else(|| {
            tonic::Status::failed_precondition(
                "binary cache storage is not configured on this server",
            )
        })
    }
}

fn parse_target(
    cache: String,
    machine: String,
) -> Result<(database::types::nix_cache::NixCacheName, database::types::WorkerName), tonic::Status>
{
    let cache = database::types::nix_cache::NixCacheName::parse(cache)
        .map_err(|error| tonic::Status::invalid_argument(format!("cache: {error}")))?;
    let machine = database::types::WorkerName::try_from(machine)
        .map_err(|error| tonic::Status::invalid_argument(format!("machine: {error}")))?;
    Ok((cache, machine))
}

fn refusal_status(refusal: features::nix_cache_machines::Refusal) -> tonic::Status {
    let message = refusal.to_string();
    match refusal {
        features::nix_cache_machines::Refusal::UnknownCache => tonic::Status::not_found(message),
        features::nix_cache_machines::Refusal::UnknownMachine
        | features::nix_cache_machines::Refusal::Revoked
        | features::nix_cache_machines::Refusal::Signature(_) => {
            tonic::Status::permission_denied(message)
        },
        features::nix_cache_machines::Refusal::KeyNameConflict => {
            tonic::Status::failed_precondition(message)
        },
        features::nix_cache_machines::Refusal::OverBudget { .. } => {
            tonic::Status::resource_exhausted(message)
        },
    }
}

const fn already_present(bytes_received: u64) -> crate::proto::UploadMachineNarResponse {
    crate::proto::UploadMachineNarResponse {
        outcome: Some(crate::proto::upload_machine_nar_response::Outcome::AlreadyPresent(())),
        bytes_received,
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::MachineCacheService for MachineCache {
    const GET_CACHE_MACHINE_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const QUERY_MACHINE_PATHS_TRANSACTIONS: database::Budget = database::Budget::of(1);
    const UPLOAD_MACHINE_NAR_TRANSACTIONS: database::Budget = database::Budget::of(2);

    async fn get_cache_machine(
        &self,
        request: tonic::Request<crate::grpc::whole::public::GetCacheMachineRequest>,
    ) -> Result<tonic::Response<crate::proto::GetCacheMachineResponse>, tonic::Status> {
        self.nar_writer()?;
        let request = request.into_inner();
        let (cache, machine) = parse_target(request.cache, request.machine)?;
        let publisher =
            features::nix_cache_machines::find_publisher(&self.state.database, &cache, &machine)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?
                .map_err(refusal_status)?;
        Ok(tonic::Response::new(crate::proto::GetCacheMachineResponse {
            public_key: publisher.public_key.as_str().to_owned(),
            upstream_public_keys: publisher
                .upstream_keys
                .as_slice()
                .iter()
                .map(|key| key.as_str().to_owned())
                .collect(),
        }))
    }

    async fn query_machine_paths(
        &self,
        request: tonic::Request<crate::grpc::whole::public::QueryMachinePathsRequest>,
    ) -> Result<tonic::Response<crate::proto::QueryMachinePathsResponse>, tonic::Status> {
        self.nar_writer()?;
        let request = request.into_inner();
        let (cache, machine) = parse_target(request.cache, request.machine)?;
        if request.store_paths.len() > features::nix_cache::QUERY_MISSING_PATHS_PER_REQUEST_MAX {
            return Err(tonic::Status::invalid_argument(format!(
                "store_paths must contain at most {} entries",
                features::nix_cache::QUERY_MISSING_PATHS_PER_REQUEST_MAX
            )));
        }
        let store_paths = request
            .store_paths
            .into_iter()
            .map(database::types::nix_cache::NixStorePath::parse)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| tonic::Status::invalid_argument(format!("store_paths: {error}")))?;
        let missing = features::nix_cache_machines::query_missing_paths(
            &self.state.database,
            &cache,
            &machine,
            store_paths,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?
        .map_err(refusal_status)?;
        Ok(tonic::Response::new(crate::proto::QueryMachinePathsResponse {
            missing_store_paths: missing
                .into_iter()
                .map(database::types::nix_cache::NixStorePath::into_string)
                .collect(),
        }))
    }

    async fn upload_machine_nar(
        &self,
        request: tonic::Request<
            crate::grpc::whole::WholeStream<crate::proto::UploadMachineNarRequest>,
        >,
    ) -> Result<tonic::Response<crate::proto::UploadMachineNarResponse>, tonic::Status> {
        let nar_writer = self.nar_writer()?;
        let mut stream = request.into_inner();
        let first_message = tokio::select! {
            biased;
            () = self.stop.closed() => {
                return Err(tonic::Status::unavailable("server is shutting down"));
            },
            timed = tokio::time::timeout(
                features::nix_cache::UPLOAD_NAR_CHUNK_TIMEOUT,
                stream.message(),
            ) => {
                timed.map_err(|_| {
                    tonic::Status::deadline_exceeded("timed out waiting for upload metadata")
                })??
            },
        };
        let first = first_message.map(|message| message.payload);
        let Some(crate::grpc::whole::public::upload_machine_nar_request::Payload::Metadata(meta)) =
            first
        else {
            return Err(tonic::Status::invalid_argument(
                "upload_machine_nar stream must start with metadata",
            ));
        };
        let (cache, machine) = parse_target(meta.cache, meta.machine)?;
        let signature = database::types::nix_cache::NixSignature::parse(meta.signature)
            .map_err(|error| tonic::Status::invalid_argument(format!("signature: {error}")))?;
        let declared = crate::grpc::nar_upload::declared_nar(
            meta.store_path,
            meta.nar_sha256,
            meta.nar_size,
            meta.file_sha256,
            meta.file_size,
            &meta.compression,
            meta.references,
        )?;
        let mut upload = features::nix_cache_machines::Upload {
            cache,
            machine,
            store_path: declared.store_path.clone(),
            nar: declared.nar,
            references: declared.references.clone(),
            signature,
        };
        let max_bytes = self.state.cache_machine_max_bytes;
        match features::nix_cache_machines::authorize_upload(
            &self.state.database,
            &upload,
            max_bytes,
        )
        .await
        .map_err(|error| crate::grpc::database_status(&error))?
        {
            features::nix_cache_machines::AuthorizeOutcome::Authorized => {},
            features::nix_cache_machines::AuthorizeOutcome::AlreadyPresent => {
                return Ok(tonic::Response::new(already_present(0)));
            },
            features::nix_cache_machines::AuthorizeOutcome::Refused(refusal) => {
                return Err(refusal_status(refusal));
            },
        }
        let permit = self
            .uploads
            .try_acquire()
            .map_err(|_| tonic::Status::unavailable("too many machine uploads at once"))?;
        let received =
            crate::grpc::nar_upload::receive(&mut stream, nar_writer, &declared, &self.stop)
                .await?;
        upload.nar.file_sha256 = received.staged.file_sha256;
        upload.nar.file_size = received.staged.file_size;
        let recorded =
            features::nix_cache_machines::record_upload(&self.state.database, upload, max_bytes)
                .await
                .map_err(|error| crate::grpc::database_status(&error))?;
        let response = match recorded {
            features::nix_cache_machines::RecordOutcome::Refused(refusal) => {
                return Err(refusal_status(refusal));
            },
            features::nix_cache_machines::RecordOutcome::Recorded(
                features::nix_cache::RecordNarinfoOutcome::Inserted,
            ) => crate::proto::UploadMachineNarResponse {
                outcome: Some(crate::proto::upload_machine_nar_response::Outcome::Created(())),
                bytes_received: received.bytes,
            },
            features::nix_cache_machines::RecordOutcome::Recorded(
                features::nix_cache::RecordNarinfoOutcome::AlreadyPresent,
            ) => already_present(received.bytes),
            features::nix_cache_machines::RecordOutcome::Recorded(
                features::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch,
            ) => {
                tracing::error!("existing NAR record disagrees with a machine's upload");
                return Err(tonic::Status::internal("existing NAR metadata mismatch"));
            },
        };
        drop(permit);
        received.record_metrics();
        Ok(tonic::Response::new(response))
    }
}
