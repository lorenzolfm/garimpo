use sha2::Digest as _;
use std::io::Read as _;
use std::io::Write as _;
use tokio::io::AsyncReadExt as _;

const LOCK_ATTEMPTS_MAX: u16 = 500;
const LOCK_RETRY: std::time::Duration = std::time::Duration::from_millis(20);

#[derive(Clone, Copy)]
pub(super) enum LockMode {
    Shared,
    Exclusive,
}

const TEMP_ATTEMPTS_MAX: u32 = 16;
const TEMP_NONCE_BYTES: usize = 8;
const CHANNEL_BUFFER_CHUNKS: usize = 4;
const HASH_READ_BUFFER_BYTES: usize = 64 * 1024;
const EINTR_RETRIES_MAX: u32 = 16;

static TEMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct LocalNarStore {
    root: std::path::PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacedNar {
    PlacedNew,
    AlreadyExisted {
        file_sha256: database::types::Sha256Digest,
        file_size: database::types::PositiveBigint,
    },
}

impl LocalNarStore {
    #[must_use]
    pub fn new(root: std::path::PathBuf) -> Self {
        Self { root }
    }

    #[must_use]
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    #[must_use]
    pub fn nar_path(&self, nar_sha256: &database::types::Sha256Digest) -> std::path::PathBuf {
        let hex = database::types::nix_cache::encode_hex_sha256(nar_sha256);
        let fanout = &hex[..2];
        self.root.join("nar").join(fanout).join(format!("{hex}.nar.zst"))
    }

    pub fn ensure_ready(&self) -> Result<(), String> {
        let nar_dir = self.root.join("nar");
        std::fs::create_dir_all(&nar_dir)
            .map_err(|error| format!("CACHE_DIR={}: {error}", self.root.display()))
    }

    fn lock_file(&self) -> std::io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.root.join("nar/.lock"))
    }

    pub(super) async fn lock(&self, mode: LockMode) -> std::io::Result<std::fs::File> {
        let store = self.clone();
        let file = tokio::task::spawn_blocking(move || store.lock_file()).await??;
        for _ in 0..LOCK_ATTEMPTS_MAX {
            let result = match mode {
                LockMode::Shared => file.try_lock_shared(),
                LockMode::Exclusive => file.try_lock(),
            };
            match result {
                Ok(()) => return Ok(file),
                Err(std::fs::TryLockError::WouldBlock) => {
                    tokio::time::sleep(LOCK_RETRY).await;
                },
                Err(std::fs::TryLockError::Error(error)) => return Err(error),
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out locking the NAR store"))
    }

    pub fn nar_exists(
        &self,
        nar_sha256: &database::types::Sha256Digest,
    ) -> Result<bool, std::io::Error> {
        let path = self.nar_path(nar_sha256);
        match std::fs::metadata(&path) {
            Ok(metadata) => Ok(metadata.is_file()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub fn allocate_temp_file(
        &self,
    ) -> Result<(std::path::PathBuf, std::fs::File), std::io::Error> {
        let tmp_dir = self.root.join("nar").join(".tmp");
        std::fs::create_dir_all(&tmp_dir)?;
        let pid = std::process::id();
        for _ in 0..TEMP_ATTEMPTS_MAX {
            let seq = TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut nonce = [0_u8; TEMP_NONCE_BYTES];
            getrandom::fill(&mut nonce)
                .map_err(|error| std::io::Error::other(format!("random nonce: {error}")))?;
            let nonce_value = u64::from_le_bytes(nonce);
            let candidate = tmp_dir.join(format!("nar.{pid}.{seq}.{nonce_value:016x}.tmp"));
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
                Ok(file) => return Ok((candidate, file)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "failed to allocate temporary NAR file",
        ))
    }

    pub fn place_compressed_nar_from_temp(
        &self,
        temp_path: &std::path::Path,
        nar_sha256: &database::types::Sha256Digest,
    ) -> Result<PlacedNar, std::io::Error> {
        let final_path = self.nar_path(nar_sha256);
        if let Some(parent) = final_path.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            drop(std::fs::remove_file(temp_path));
            return Err(error);
        }
        let link_result = std::fs::hard_link(temp_path, &final_path);
        drop(std::fs::remove_file(temp_path));
        match link_result {
            Ok(()) => Ok(PlacedNar::PlacedNew),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let (file_sha256, file_size) =
                    hash_existing_nar_file(&final_path, features::nix_cache::CACHE_NAR_BYTES_MAX)?;
                Ok(PlacedNar::AlreadyExisted { file_sha256, file_size })
            },
            Err(error) => Err(error),
        }
    }

    pub fn write_compressed_nar_bytes(
        &self,
        nar_sha256: &database::types::Sha256Digest,
        compressed_bytes: &[u8],
    ) -> Result<PlacedNar, std::io::Error> {
        if compressed_bytes.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "compressed NAR must not be empty",
            ));
        }
        let length = u64::try_from(compressed_bytes.len()).unwrap_or(u64::MAX);
        if length > features::nix_cache::CACHE_NAR_BYTES_MAX {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "compressed NAR exceeds maximum size",
            ));
        }
        let (temp_path, mut temp_file) = self.allocate_temp_file()?;
        if let Err(error) =
            temp_file.write_all(compressed_bytes).and_then(|()| temp_file.sync_all())
        {
            drop(temp_file);
            drop(std::fs::remove_file(&temp_path));
            return Err(error);
        }
        drop(temp_file);
        self.place_compressed_nar_from_temp(&temp_path, nar_sha256)
    }
}

fn hash_existing_nar_file(
    path: &std::path::Path,
    max_bytes: u64,
) -> Result<(database::types::Sha256Digest, database::types::PositiveBigint), std::io::Error> {
    let mut file = std::fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "NAR path is not a regular file",
        ));
    }
    if metadata.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "existing NAR exceeds maximum size",
        ));
    }
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0_u8; HASH_READ_BUFFER_BYTES];
    let mut total: u64 = 0;
    let mut eintr_retries: u32 = 0;
    loop {
        let read = match file.read(&mut buffer) {
            Ok(count) => {
                eintr_retries = 0;
                count
            },
            Err(error)
                if error.kind() == std::io::ErrorKind::Interrupted
                    && eintr_retries < EINTR_RETRIES_MAX =>
            {
                eintr_retries += 1;
                continue;
            },
            Err(error) => return Err(error),
        };
        if read == 0 {
            break;
        }
        let chunk_len = u64::try_from(read).unwrap_or(u64::MAX);
        total = total.saturating_add(chunk_len);
        if total > max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "existing NAR exceeds maximum size",
            ));
        }
        hasher.update(&buffer[..read]);
    }
    let total_i64 = i64::try_from(total).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "existing NAR size overflows i64")
    })?;
    let file_size = database::types::PositiveBigint::try_from(total_i64).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "existing NAR file is empty")
    })?;
    let digest: [u8; database::types::SHA256_BYTES] = hasher.finalize().into();
    Ok((database::types::Sha256Digest::from(digest), file_size))
}

impl features::nix_cache::NarReader for LocalNarStore {
    fn read_guard(
        &self,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::nix_cache::StoreGuard,
                        features::nix_cache::NarStoreError,
                    >,
                > + Send
                + '_,
        >,
    > {
        Box::pin(async move {
            let guard = self
                .lock(LockMode::Shared)
                .await
                .map_err(|error| features::nix_cache::NarStoreError::Io(error.to_string()))?;
            let guard: features::nix_cache::StoreGuard = Box::new(guard);
            Ok(guard)
        })
    }

    fn open_nar<'a>(
        &'a self,
        nar_sha256: &'a database::types::Sha256Digest,
        expected_size_bytes: u64,
        max_size_bytes: u64,
        mode: features::nix_cache::NarReadMode,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::nix_cache::OpenNarOutcome,
                        features::nix_cache::NarStoreError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        let path = self.nar_path(nar_sha256);
        Box::pin(async move {
            assert!(expected_size_bytes > 0);
            assert!(max_size_bytes > 0);
            if expected_size_bytes > max_size_bytes {
                return Err(features::nix_cache::NarStoreError::TooLarge {
                    size_bytes: expected_size_bytes,
                    max_bytes: max_size_bytes,
                });
            }
            let file = match tokio::fs::File::open(&path).await {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(features::nix_cache::OpenNarOutcome::NotFound);
                },
                Err(error) => {
                    return Err(features::nix_cache::NarStoreError::Io(error.to_string()));
                },
            };
            let metadata = file
                .metadata()
                .await
                .map_err(|error| features::nix_cache::NarStoreError::Io(error.to_string()))?;
            if !metadata.is_file() {
                return Err(features::nix_cache::NarStoreError::Io(
                    "NAR entry is not a regular file".to_owned(),
                ));
            }
            if metadata.len() > max_size_bytes {
                return Err(features::nix_cache::NarStoreError::TooLarge {
                    size_bytes: metadata.len(),
                    max_bytes: max_size_bytes,
                });
            }
            if metadata.len() != expected_size_bytes {
                return Err(features::nix_cache::NarStoreError::SizeMismatch {
                    expected_bytes: expected_size_bytes,
                    actual_bytes: metadata.len(),
                });
            }
            let body = match mode {
                features::nix_cache::NarReadMode::Head => features::nix_cache::NarBody::Empty,
                features::nix_cache::NarReadMode::Get => {
                    let guard = file.into_std().await;
                    guard.try_lock_shared().map_err(|error| {
                        features::nix_cache::NarStoreError::Io(error.to_string())
                    })?;
                    let file = tokio::fs::File::from_std(guard.try_clone().map_err(|error| {
                        features::nix_cache::NarStoreError::Io(error.to_string())
                    })?);
                    let (sender, receiver) = tokio::sync::mpsc::channel(CHANNEL_BUFFER_CHUNKS);
                    tokio::spawn(stream_nar_file(file, expected_size_bytes, sender));
                    features::nix_cache::NarBody::Stream {
                        chunks: receiver,
                        guard: Box::new(guard),
                    }
                },
            };
            Ok(features::nix_cache::OpenNarOutcome::Opened(features::nix_cache::OpenedNar {
                size_bytes: expected_size_bytes,
                body,
            }))
        })
    }
}

async fn send_stream_error(
    sender: &tokio::sync::mpsc::Sender<Result<Vec<u8>, std::io::Error>>,
    deadline: tokio::time::Instant,
    error: std::io::Error,
) {
    if tokio::time::Instant::now() >= deadline {
        drop(sender.try_send(Err(error)));
        return;
    }
    drop(tokio::time::timeout_at(deadline, sender.send(Err(error))).await);
}

async fn stream_nar_file(
    mut file: tokio::fs::File,
    expected_size_bytes: u64,
    sender: tokio::sync::mpsc::Sender<Result<Vec<u8>, std::io::Error>>,
) {
    assert!(expected_size_bytes > 0);
    let deadline = tokio::time::Instant::now() + features::nix_cache::CACHE_NAR_TRANSFER_TIMEOUT;
    let mut remaining = expected_size_bytes;
    let mut buffer = vec![0_u8; features::nix_cache::CACHE_NAR_CHUNK_BYTES];
    while remaining > 0 {
        assert!(remaining <= expected_size_bytes);
        let now = tokio::time::Instant::now();
        if now >= deadline {
            send_stream_error(
                &sender,
                deadline,
                std::io::Error::new(std::io::ErrorKind::TimedOut, "NAR transfer deadline exceeded"),
            )
            .await;
            return;
        }
        let wait = deadline
            .saturating_duration_since(now)
            .min(features::nix_cache::CACHE_NAR_READ_TIMEOUT);
        let to_read = usize::try_from(remaining).unwrap_or(buffer.len()).min(buffer.len());
        let read_outcome = tokio::time::timeout(wait, file.read(&mut buffer[..to_read])).await;
        match read_outcome {
            Err(_) => {
                send_stream_error(
                    &sender,
                    deadline,
                    std::io::Error::new(std::io::ErrorKind::TimedOut, "NAR file read timed out"),
                )
                .await;
                return;
            },
            Ok(Err(error)) => {
                send_stream_error(&sender, deadline, error).await;
                return;
            },
            Ok(Ok(0)) => {
                send_stream_error(
                    &sender,
                    deadline,
                    std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "NAR file shorter than expected size",
                    ),
                )
                .await;
                return;
            },
            Ok(Ok(count)) => {
                assert!(count <= to_read);
                let count_u64 = u64::try_from(count).unwrap_or(u64::MAX);
                remaining = remaining.saturating_sub(count_u64);
                let chunk = buffer[..count].to_vec();
                match tokio::time::timeout_at(deadline, sender.send(Ok(chunk))).await {
                    Ok(Ok(())) => {},
                    Ok(Err(_)) | Err(_) => return,
                }
            },
        }
    }
    let wait = deadline
        .saturating_duration_since(tokio::time::Instant::now())
        .min(features::nix_cache::CACHE_NAR_READ_TIMEOUT);
    let mut trailing = [0_u8; 1];
    match tokio::time::timeout(wait, file.read(&mut trailing)).await {
        Ok(Ok(0)) => {},
        Ok(Ok(_)) => {
            send_stream_error(
                &sender,
                deadline,
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "NAR file longer than expected size",
                ),
            )
            .await;
        },
        Ok(Err(error)) => {
            send_stream_error(&sender, deadline, error).await;
        },
        Err(_) => {
            send_stream_error(
                &sender,
                deadline,
                std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "NAR file trailing check timed out",
                ),
            )
            .await;
        },
    }
}

struct TempFileGuard {
    path: Option<std::path::PathBuf>,
}

impl TempFileGuard {
    fn new(path: std::path::PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) -> std::path::PathBuf {
        self.path.take().unwrap_or_else(|| unreachable!("TempFileGuard disarmed twice"))
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            drop(std::fs::remove_file(path));
        }
    }
}

fn verify_zstd_nar_file(
    temp_path: &std::path::Path,
    expected_nar_sha256: database::types::Sha256Digest,
    expected_nar_size: u64,
) -> Result<(), features::nix_cache::NarWriteError> {
    assert!(expected_nar_size > 0);
    assert!(expected_nar_size <= features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX);
    let file = std::fs::File::open(temp_path)
        .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
    let mut decoder = zstd::stream::read::Decoder::new(file).map_err(|error| {
        features::nix_cache::NarWriteError::InvalidData(format!("invalid zstd stream: {error}"))
    })?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0_u8; HASH_READ_BUFFER_BYTES];
    let mut total: u64 = 0;
    let mut eintr_retries: u32 = 0;
    loop {
        let read = match decoder.read(&mut buffer) {
            Ok(count) => {
                eintr_retries = 0;
                count
            },
            Err(error)
                if error.kind() == std::io::ErrorKind::Interrupted
                    && eintr_retries < EINTR_RETRIES_MAX =>
            {
                eintr_retries += 1;
                continue;
            },
            Err(error) => {
                return Err(features::nix_cache::NarWriteError::InvalidData(format!(
                    "decompressing uploaded NAR: {error}"
                )));
            },
        };
        if read == 0 {
            break;
        }
        assert!(read <= buffer.len());
        let chunk_len = u64::try_from(read).unwrap_or(u64::MAX);
        total = total.saturating_add(chunk_len);
        if total > features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX {
            return Err(features::nix_cache::NarWriteError::TooLarge {
                size_bytes: total,
                max_bytes: features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX,
            });
        }
        if total > expected_nar_size {
            return Err(features::nix_cache::NarWriteError::InvalidData(
                "decompressed NAR exceeds declared nar_size".to_owned(),
            ));
        }
        hasher.update(&buffer[..read]);
    }
    if total != expected_nar_size {
        return Err(features::nix_cache::NarWriteError::InvalidData(format!(
            "decompressed NAR size {total} does not match declared nar_size {expected_nar_size}"
        )));
    }
    assert_eq!(total, expected_nar_size);
    let digest: [u8; database::types::SHA256_BYTES] = hasher.finalize().into();
    if database::types::Sha256Digest::from(digest) != expected_nar_sha256 {
        return Err(features::nix_cache::NarWriteError::InvalidData(
            "decompressed NAR SHA-256 does not match declared nar_sha256".to_owned(),
        ));
    }
    Ok(())
}

fn receive_verified_nar(
    store: &LocalNarStore,
    nar_sha256: database::types::Sha256Digest,
    expected_nar_size: database::types::PositiveBigint,
    expected_file_sha256: database::types::Sha256Digest,
    expected_file_size: database::types::PositiveBigint,
    mut chunks: tokio::sync::mpsc::Receiver<features::nix_cache::NarUploadChunk>,
) -> Result<(TempFileGuard, features::nix_cache::NarTimings), features::nix_cache::NarWriteError> {
    let expected_nar_size_u64 = u64::try_from(*expected_nar_size)
        .unwrap_or_else(|_| unreachable!("PositiveBigint is strictly positive"));
    let expected_file_size_u64 = u64::try_from(*expected_file_size)
        .unwrap_or_else(|_| unreachable!("PositiveBigint is strictly positive"));
    assert!(expected_nar_size_u64 > 0);
    assert!(expected_file_size_u64 > 0);
    if expected_file_size_u64 > features::nix_cache::CACHE_NAR_BYTES_MAX {
        return Err(features::nix_cache::NarWriteError::TooLarge {
            size_bytes: expected_file_size_u64,
            max_bytes: features::nix_cache::CACHE_NAR_BYTES_MAX,
        });
    }
    if expected_nar_size_u64 > features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX {
        return Err(features::nix_cache::NarWriteError::TooLarge {
            size_bytes: expected_nar_size_u64,
            max_bytes: features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX,
        });
    }

    let allocation = std::time::Instant::now();
    let (temp_path, mut temp_file) = store
        .allocate_temp_file()
        .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
    let guard = TempFileGuard::new(temp_path);

    let mut file_hasher = sha2::Sha256::new();
    let mut chunks_received: u32 = 0;
    let mut total_compressed: u64 = 0;
    let mut finished = false;
    let mut storage = allocation.elapsed();
    while let Some(item) = chunks.blocking_recv() {
        match item {
            features::nix_cache::NarUploadChunk::Data(chunk) => {
                if chunks_received >= features::nix_cache::UPLOAD_NAR_CHUNKS_MAX {
                    return Err(features::nix_cache::NarWriteError::InvalidData(
                        "upload exceeded maximum chunk count".to_owned(),
                    ));
                }
                if chunk.is_empty() || chunk.len() > features::nix_cache::UPLOAD_NAR_CHUNK_BYTES_MAX
                {
                    return Err(features::nix_cache::NarWriteError::InvalidData(
                        "upload chunk size out of bounds".to_owned(),
                    ));
                }
                let chunk_len = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
                total_compressed = total_compressed.saturating_add(chunk_len);
                if total_compressed > features::nix_cache::CACHE_NAR_BYTES_MAX {
                    return Err(features::nix_cache::NarWriteError::TooLarge {
                        size_bytes: total_compressed,
                        max_bytes: features::nix_cache::CACHE_NAR_BYTES_MAX,
                    });
                }
                if total_compressed > expected_file_size_u64 {
                    return Err(features::nix_cache::NarWriteError::InvalidData(
                        "uploaded bytes exceed declared file_size".to_owned(),
                    ));
                }
                chunks_received += 1;
                let write = std::time::Instant::now();
                temp_file
                    .write_all(&chunk)
                    .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
                file_hasher.update(&chunk);
                storage += write.elapsed();
            },
            features::nix_cache::NarUploadChunk::Finish => {
                finished = true;
                break;
            },
        }
    }
    if !finished {
        return Err(features::nix_cache::NarWriteError::Io(
            "upload stream closed before completion".to_owned(),
        ));
    }
    if total_compressed != expected_file_size_u64 {
        return Err(features::nix_cache::NarWriteError::InvalidData(format!(
            "uploaded {total_compressed} bytes, expected file_size {expected_file_size_u64}"
        )));
    }
    assert_eq!(total_compressed, expected_file_size_u64);
    assert!(chunks_received <= features::nix_cache::UPLOAD_NAR_CHUNKS_MAX);
    let finalize = std::time::Instant::now();
    let file_digest: [u8; database::types::SHA256_BYTES] = file_hasher.finalize().into();
    if database::types::Sha256Digest::from(file_digest) != expected_file_sha256 {
        return Err(features::nix_cache::NarWriteError::InvalidData(
            "uploaded compressed NAR SHA-256 does not match declared file_sha256".to_owned(),
        ));
    }
    temp_file
        .sync_all()
        .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
    drop(temp_file);
    storage += finalize.elapsed();

    let temp_path_ref =
        guard.path.as_deref().unwrap_or_else(|| unreachable!("TempFileGuard holds temp path"));
    let verify = std::time::Instant::now();
    verify_zstd_nar_file(temp_path_ref, nar_sha256, expected_nar_size_u64)?;

    Ok((guard, features::nix_cache::NarTimings { storage, verification: verify.elapsed() }))
}

impl features::nix_cache::NarWriter for LocalNarStore {
    fn receive_and_store_nar<'a>(
        &'a self,
        nar_sha256: database::types::Sha256Digest,
        expected_nar_size: database::types::PositiveBigint,
        expected_file_sha256: database::types::Sha256Digest,
        expected_file_size: database::types::PositiveBigint,
        chunks: tokio::sync::mpsc::Receiver<features::nix_cache::NarUploadChunk>,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::nix_cache::StagedNar,
                        features::nix_cache::NarWriteError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        let store = self.clone();
        Box::pin(async move {
            let task_error = |error| {
                features::nix_cache::NarWriteError::Io(format!("NAR writer task failed: {error}"))
            };
            let (mut verified, timings) = tokio::task::spawn_blocking(move || {
                receive_verified_nar(
                    &store,
                    nar_sha256,
                    expected_nar_size,
                    expected_file_sha256,
                    expected_file_size,
                    chunks,
                )
            })
            .await
            .map_err(task_error)??;
            let lock = self
                .lock(LockMode::Shared)
                .await
                .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
            let store = self.clone();
            tokio::task::spawn_blocking(move || {
                let placed = store
                    .place_compressed_nar_from_temp(&verified.disarm(), &nar_sha256)
                    .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
                let (file_sha256, file_size) = match placed {
                    PlacedNar::PlacedNew => (expected_file_sha256, expected_file_size),
                    PlacedNar::AlreadyExisted { file_sha256, file_size } => {
                        (file_sha256, file_size)
                    },
                };
                Ok(features::nix_cache::StagedNar {
                    timings,
                    guard: Box::new(lock),
                    file_sha256,
                    file_size,
                })
            })
            .await
            .map_err(task_error)?
        })
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test(start_paused = true)]
    async fn cache_store_lock_times_out_on_contention_and_recovers_after_release() {
        let root = std::env::temp_dir().join(format!("cache-lock-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();
        let shared = crate::cache::store::LockMode::Shared;
        let exclusive = crate::cache::store::LockMode::Exclusive;
        let reader = store.lock(shared).await.unwrap();
        drop(store.lock(shared).await.unwrap());
        let error = store.lock(exclusive).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        drop(reader);
        let collector = store.lock(exclusive).await.unwrap();
        let error = store.lock(shared).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        drop(collector);
        drop(store.lock(shared).await.unwrap());
        std::fs::remove_dir_all(root).unwrap();
    }
}
