const CHANNEL_BUFFER: usize = 16;
pub(crate) const CLEANUP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

const _: () = assert!(CHANNEL_BUFFER > 0);
const _: () = assert!(!CLEANUP_WAIT.is_zero());

pub(super) trait NarChunks {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, tonic::Status>;
}

impl NarChunks for crate::grpc::whole::WholeStream<crate::proto::UploadNarRequest> {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, tonic::Status> {
        match self.message().await?.map(|message| message.payload) {
            None => Ok(None),
            Some(crate::grpc::whole::public::upload_nar_request::Payload::Chunk(bytes)) => {
                Ok(Some(bytes))
            },
            Some(crate::grpc::whole::public::upload_nar_request::Payload::Metadata(_)) => {
                Err(second_metadata())
            },
        }
    }
}

impl NarChunks for crate::grpc::whole::WholeStream<crate::proto::UploadMachineNarRequest> {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, tonic::Status> {
        match self.message().await?.map(|message| message.payload) {
            None => Ok(None),
            Some(crate::grpc::whole::public::upload_machine_nar_request::Payload::Chunk(bytes)) => {
                Ok(Some(bytes))
            },
            Some(crate::grpc::whole::public::upload_machine_nar_request::Payload::Metadata(_)) => {
                Err(second_metadata())
            },
        }
    }
}

fn second_metadata() -> tonic::Status {
    tonic::Status::invalid_argument(
        "upload_nar stream must contain metadata only in the first message",
    )
}

pub(super) struct DeclaredNar {
    pub(super) store_path: database::types::nix_cache::NixStorePath,
    pub(super) nar: database::queries::nix_cache::NarInput,
    pub(super) file_bytes: u64,
    pub(super) references: database::types::nix_cache::NixReferences,
}

pub(super) fn declared_nar(
    store_path: String,
    nar_sha256: Vec<u8>,
    nar_bytes: u64,
    file_sha256: Vec<u8>,
    file_bytes: u64,
    compression: &crate::grpc::whole::public::NarCompressionInput,
    references: Vec<String>,
) -> Result<DeclaredNar, tonic::Status> {
    let store_path = database::types::nix_cache::NixStorePath::parse(store_path)
        .map_err(|error| tonic::Status::invalid_argument(format!("store_path: {error}")))?;
    let nar_sha256 = database::types::Sha256Digest::try_from(nar_sha256)
        .map_err(|_| tonic::Status::invalid_argument("nar_sha256 must be exactly 32 bytes"))?;
    let nar_size = declared_size(
        "nar_size",
        nar_bytes,
        features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX,
    )?;
    let file_sha256 = database::types::Sha256Digest::try_from(file_sha256)
        .map_err(|_| tonic::Status::invalid_argument("file_sha256 must be exactly 32 bytes"))?;
    let file_size =
        declared_size("file_size", file_bytes, features::nix_cache::CACHE_NAR_BYTES_MAX)?;
    let compression = match compression.compression {
        crate::grpc::whole::public::nar_compression_input::Compression::Zstd(()) => {
            database::types::nix_cache::NixNarCompression::Zstd
        },
    };
    let references = database::types::nix_cache::NixReferences::parse_and_sort(references)
        .map_err(|error| tonic::Status::invalid_argument(format!("references: {error}")))?;
    Ok(DeclaredNar {
        store_path,
        nar: database::queries::nix_cache::NarInput {
            nar_sha256,
            nar_size,
            file_sha256,
            file_size,
            compression,
        },
        file_bytes,
        references,
    })
}

fn declared_size(
    field: &str,
    bytes: u64,
    max: u64,
) -> Result<database::types::PositiveBigint, tonic::Status> {
    i64::try_from(bytes)
        .ok()
        .filter(|_| bytes <= max)
        .and_then(|bytes| database::types::PositiveBigint::try_from(bytes).ok())
        .ok_or_else(|| tonic::Status::invalid_argument(format!("{field} must be in 1..={max}")))
}

pub(super) struct ReceivedNar {
    pub(super) staged: features::nix_cache::StagedNar,
    pub(super) bytes: u64,
    transfer: std::time::Duration,
    receive: std::time::Duration,
    backpressure: std::time::Duration,
}

impl ReceivedNar {
    pub(super) fn record_metrics(&self) {
        features::metrics::record_nar_upload(
            self.bytes,
            self.transfer,
            self.receive,
            self.backpressure,
            &self.staged.timings,
        );
    }
}

async fn wait_writer_abort(
    mut writer_task: tokio::task::JoinHandle<
        Result<features::nix_cache::StagedNar, features::nix_cache::NarWriteError>,
    >,
) {
    match tokio::time::timeout(CLEANUP_WAIT, &mut writer_task).await {
        Ok(Ok(_)) => {},
        Ok(Err(error)) => {
            tracing::error!(%error, "NAR upload writer task failed during abort");
        },
        Err(_) => {
            writer_task.abort();
            tracing::warn!("timed out waiting for NAR upload writer task to abort");
        },
    }
}

async fn abort_writer(
    chunk_tx: tokio::sync::mpsc::Sender<features::nix_cache::NarUploadChunk>,
    writer_task: tokio::task::JoinHandle<
        Result<features::nix_cache::StagedNar, features::nix_cache::NarWriteError>,
    >,
) {
    drop(chunk_tx);
    wait_writer_abort(writer_task).await;
}

pub(super) async fn receive(
    stream: &mut impl NarChunks,
    nar_writer: std::sync::Arc<dyn features::nix_cache::NarWriter>,
    declared: &DeclaredNar,
    stop: &stop::Stop,
) -> Result<ReceivedNar, tonic::Status> {
    let nar = declared.nar;
    let file_bytes = declared.file_bytes;
    let (chunk_tx, chunk_rx) = tokio::sync::mpsc::channel(CHANNEL_BUFFER);
    let writer_task = tokio::spawn(async move {
        nar_writer
            .receive_and_store_nar(
                nar.nar_sha256,
                nar.nar_size,
                nar.file_sha256,
                nar.file_size,
                chunk_rx,
            )
            .await
    });

    let deadline = tokio::time::Instant::now() + features::nix_cache::CACHE_NAR_TRANSFER_TIMEOUT;
    let mut chunks_received: u32 = 0;
    let mut bytes_received: u64 = 0;
    let mut writer_closed_early = false;
    let mut receive = std::time::Duration::ZERO;
    let mut backpressure = std::time::Duration::ZERO;
    let transfer_start = std::time::Instant::now();
    let mut stopped = std::pin::pin!(stop.closed());
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            abort_writer(chunk_tx, writer_task).await;
            return Err(tonic::Status::deadline_exceeded("NAR upload transfer timed out"));
        }
        let wait = deadline
            .saturating_duration_since(now)
            .min(features::nix_cache::UPLOAD_NAR_CHUNK_TIMEOUT);
        let read = std::time::Instant::now();
        let result = tokio::select! {
            biased;
            () = &mut stopped => {
                abort_writer(chunk_tx, writer_task).await;
                return Err(tonic::Status::unavailable("server is shutting down"));
            },
            timed = tokio::time::timeout(wait, stream.next_chunk()) => {
                let Ok(result) = timed else {
                    abort_writer(chunk_tx, writer_task).await;
                    return Err(tonic::Status::deadline_exceeded(
                        "timed out waiting for next NAR upload chunk",
                    ));
                };
                result
            },
        };
        receive += read.elapsed();
        let next = match result {
            Ok(next) => next,
            Err(status) => {
                abort_writer(chunk_tx, writer_task).await;
                return Err(status);
            },
        };
        let Some(chunk) = next else {
            break;
        };
        if chunks_received >= features::nix_cache::UPLOAD_NAR_CHUNKS_MAX {
            abort_writer(chunk_tx, writer_task).await;
            return Err(tonic::Status::resource_exhausted(
                "upload_nar exceeded maximum chunk count",
            ));
        }
        if chunk.is_empty() || chunk.len() > features::nix_cache::UPLOAD_NAR_CHUNK_BYTES_MAX {
            abort_writer(chunk_tx, writer_task).await;
            return Err(tonic::Status::invalid_argument(format!(
                "chunk size must be in 1..={}",
                features::nix_cache::UPLOAD_NAR_CHUNK_BYTES_MAX
            )));
        }
        let chunk_len = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
        bytes_received = bytes_received.saturating_add(chunk_len);
        if bytes_received > file_bytes {
            abort_writer(chunk_tx, writer_task).await;
            return Err(tonic::Status::invalid_argument(
                "uploaded NAR bytes exceed declared file_size",
            ));
        }
        chunks_received += 1;
        let send_start = std::time::Instant::now();
        let sent = tokio::select! {
            biased;
            () = &mut stopped => {
                abort_writer(chunk_tx, writer_task).await;
                return Err(tonic::Status::unavailable("server is shutting down"));
            },
            sent = tokio::time::timeout_at(
                deadline,
                chunk_tx.send(features::nix_cache::NarUploadChunk::Data(chunk)),
            ) => sent,
        };
        match sent {
            Ok(Ok(())) => backpressure += send_start.elapsed(),
            Ok(Err(_)) => {
                writer_closed_early = true;
                break;
            },
            Err(_) => {
                abort_writer(chunk_tx, writer_task).await;
                return Err(tonic::Status::deadline_exceeded("NAR upload transfer timed out"));
            },
        }
    }

    if !writer_closed_early {
        if bytes_received != file_bytes {
            abort_writer(chunk_tx, writer_task).await;
            return Err(tonic::Status::invalid_argument(format!(
                "uploaded {bytes_received} bytes, expected file_size {file_bytes}"
            )));
        }
        let send_start = std::time::Instant::now();
        let sent = tokio::select! {
            biased;
            () = &mut stopped => {
                abort_writer(chunk_tx, writer_task).await;
                return Err(tonic::Status::unavailable("server is shutting down"));
            },
            sent = tokio::time::timeout_at(
                deadline,
                chunk_tx.send(features::nix_cache::NarUploadChunk::Finish),
            ) => sent,
        };
        let Ok(sent) = sent else {
            abort_writer(chunk_tx, writer_task).await;
            return Err(tonic::Status::deadline_exceeded("NAR upload transfer timed out"));
        };
        backpressure += send_start.elapsed();
        drop(sent);
    }
    let transfer = transfer_start.elapsed();
    drop(chunk_tx);

    let mut writer_task = writer_task;
    let finalized = tokio::select! {
        biased;
        () = &mut stopped => {
            wait_writer_abort(writer_task).await;
            return Err(tonic::Status::unavailable("server is shutting down"));
        },
        result = tokio::time::timeout_at(deadline, &mut writer_task) => result,
    };
    let staged = match finalized {
        Ok(Ok(Ok(staged))) => staged,
        Ok(Ok(Err(features::nix_cache::NarWriteError::InvalidData(message)))) => {
            return Err(tonic::Status::invalid_argument(message));
        },
        Ok(Ok(Err(error @ features::nix_cache::NarWriteError::TooLarge { .. }))) => {
            return Err(tonic::Status::resource_exhausted(error.to_string()));
        },
        Ok(Ok(Err(features::nix_cache::NarWriteError::Io(message)))) => {
            tracing::error!(%message, "NAR store write error during upload");
            return Err(tonic::Status::internal("failed to store uploaded NAR"));
        },
        Ok(Err(error)) => {
            tracing::error!(%error, "NAR upload writer task failed");
            return Err(tonic::Status::internal("failed to store uploaded NAR"));
        },
        Err(_) => {
            writer_task.abort();
            return Err(tonic::Status::deadline_exceeded("NAR upload finalization timed out"));
        },
    };
    Ok(ReceivedNar { staged, bytes: bytes_received, transfer, receive, backpressure })
}
