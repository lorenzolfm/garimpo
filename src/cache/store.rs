use sha2::Digest as _;
use std::io::Read as _;
use std::io::Write as _;
use std::os::unix::fs::MetadataExt as _;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncSeekExt as _;
use zstd::stream::raw::Operation as _;

const LOCK_ATTEMPTS_MAX: u16 = 500;
const LOCK_RETRY: std::time::Duration = std::time::Duration::from_millis(20);
const FILE_LOCK_ATTEMPTS_MAX: u16 = 2000;
const FILE_LOCK_RETRY: std::time::Duration = std::time::Duration::from_millis(5);
const PLACE_ATTEMPTS_MAX: u32 = 16;

const _: () = assert!(LOCK_ATTEMPTS_MAX > 0);
const _: () = assert!(!LOCK_RETRY.is_zero());
const _: () = assert!(FILE_LOCK_ATTEMPTS_MAX > 0);
const _: () = assert!(!FILE_LOCK_RETRY.is_zero());
const _: () = assert!(PLACE_ATTEMPTS_MAX > 0);

#[derive(Clone, Copy)]
pub(super) enum LockMode {
    Shared,
    Exclusive,
}

const TEMP_ATTEMPTS_MAX: u32 = 16;
const TEMP_NONCE_BYTES: usize = 8;
const CHANNEL_BUFFER_CHUNKS: usize = 4;
const VERIFIER_CHANNEL_CHUNKS: usize = 16;
const HASH_READ_BUFFER_BYTES: usize = 64 * 1024;
const EINTR_RETRIES_MAX: u32 = 16;

const _: () = assert!(VERIFIER_CHANNEL_CHUNKS > 0);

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

    fn open_lock_file(&self, relative_path: &str) -> std::io::Result<std::fs::File> {
        std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.root.join(relative_path))
    }

    pub(super) async fn lock(&self, mode: LockMode) -> std::io::Result<std::fs::File> {
        let store = self.clone();
        let file = tokio::task::spawn_blocking(move || store.open_lock_file("nar/.lock")).await??;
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

    pub(super) async fn wait_for_readers(&self) -> std::io::Result<()> {
        let lock = self.lock(LockMode::Exclusive).await?;
        drop(lock);
        Ok(())
    }

    pub(super) async fn try_lock_retention(&self) -> std::io::Result<Option<std::fs::File>> {
        let store = self.clone();
        let file = tokio::task::spawn_blocking(move || store.open_lock_file("nar/.retention.lock"))
            .await??;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(error)) => Err(error),
        }
    }

    #[cfg(feature = "testing")]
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

    pub(super) fn lock_existing_nar(
        &self,
        nar_sha256: &database::types::Sha256Digest,
    ) -> Result<Option<std::fs::File>, std::io::Error> {
        let final_path = self.nar_path(nar_sha256);
        for _ in 0..PLACE_ATTEMPTS_MAX {
            match std::fs::symlink_metadata(&final_path) {
                Ok(meta) if !meta.is_file() => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "NAR path is not a regular file",
                    ));
                },
                Ok(_) => {},
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error),
            }
            if let Some(existing) = open_and_lock_existing_nar(&final_path)? {
                return Ok(Some(existing));
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "failed to lock existing NAR file after retries",
        ))
    }

    pub(super) fn place_locked_nar_from_temp(
        &self,
        verified: VerifiedTempNar,
        nar_sha256: &database::types::Sha256Digest,
    ) -> Result<(PlacedNar, std::fs::File), std::io::Error> {
        let final_path = self.nar_path(nar_sha256);
        let Some(parent) = final_path.parent() else {
            unreachable!("nar_path always has a fanout parent directory");
        };
        std::fs::create_dir_all(parent)?;
        let VerifiedTempNar { file: temp_file, temp } = verified;
        for _ in 0..PLACE_ATTEMPTS_MAX {
            match std::fs::hard_link(temp.path(), &final_path) {
                Ok(()) => {
                    drop(temp);
                    return Ok((PlacedNar::PlacedNew, temp_file));
                },
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let Some(mut existing) = open_and_lock_existing_nar(&final_path)? else {
                        continue;
                    };
                    let (file_sha256, file_size) =
                        hash_nar_file(&mut existing, features::nix_cache::CACHE_NAR_BYTES_MAX)?;
                    drop(temp);
                    return Ok((PlacedNar::AlreadyExisted { file_sha256, file_size }, existing));
                },
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "failed to place and lock NAR file after retries",
        ))
    }

    #[cfg(feature = "testing")]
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
        let temp = TempFileGuard::new(temp_path);
        temp_file.write_all(compressed_bytes).and_then(|()| temp_file.sync_all())?;
        let verified = VerifiedTempNar::lock(temp, temp_file)?;
        let (placed, guard) = self.place_locked_nar_from_temp(verified, nar_sha256)?;
        drop(guard);
        Ok(placed)
    }
}

fn open_and_lock_existing_nar(
    final_path: &std::path::Path,
) -> Result<Option<std::fs::File>, std::io::Error> {
    let initial_meta = match std::fs::symlink_metadata(final_path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !initial_meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "NAR path is not a regular file",
        ));
    }
    let existing = match std::fs::File::open(final_path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    lock_file_shared_blocking(&existing)?;
    let file_meta = existing.metadata()?;
    let path_meta = match std::fs::symlink_metadata(final_path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !path_meta.is_file()
        || path_meta.dev() != file_meta.dev()
        || path_meta.ino() != file_meta.ino()
    {
        return Ok(None);
    }
    Ok(Some(existing))
}

fn lock_file_shared_blocking(file: &std::fs::File) -> std::io::Result<()> {
    for _ in 0..FILE_LOCK_ATTEMPTS_MAX {
        match file.try_lock_shared() {
            Ok(()) => return Ok(()),
            Err(std::fs::TryLockError::WouldBlock) => {
                std::thread::sleep(FILE_LOCK_RETRY);
            },
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out locking NAR file"))
}

async fn lock_file_shared_async(file: &std::fs::File) -> std::io::Result<()> {
    for _ in 0..FILE_LOCK_ATTEMPTS_MAX {
        match file.try_lock_shared() {
            Ok(()) => return Ok(()),
            Err(std::fs::TryLockError::WouldBlock) => {
                tokio::time::sleep(FILE_LOCK_RETRY).await;
            },
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out locking NAR file"))
}

pub(super) fn hash_nar_file(
    file: &mut std::fs::File,
    max_bytes: u64,
) -> Result<(database::types::Sha256Digest, database::types::PositiveBigint), std::io::Error> {
    assert!(max_bytes > 0);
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
    assert!(total <= max_bytes);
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
                features::nix_cache::NarReadMode::Get { offset } => {
                    assert!(offset < expected_size_bytes);
                    let guard = file.into_std().await;
                    lock_file_shared_async(&guard).await.map_err(|error| {
                        features::nix_cache::NarStoreError::Io(error.to_string())
                    })?;
                    let mut file =
                        tokio::fs::File::from_std(guard.try_clone().map_err(|error| {
                            features::nix_cache::NarStoreError::Io(error.to_string())
                        })?);
                    file.seek(std::io::SeekFrom::Start(offset)).await.map_err(|error| {
                        features::nix_cache::NarStoreError::Io(error.to_string())
                    })?;
                    let (sender, receiver) = tokio::sync::mpsc::channel(CHANNEL_BUFFER_CHUNKS);
                    tokio::spawn(stream_nar_file(file, expected_size_bytes - offset, sender));
                    features::nix_cache::NarBody::Stream {
                        offset,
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
    length_bytes: u64,
    sender: tokio::sync::mpsc::Sender<Result<Vec<u8>, std::io::Error>>,
) {
    assert!(length_bytes > 0);
    let deadline = tokio::time::Instant::now() + features::nix_cache::CACHE_NAR_TRANSFER_TIMEOUT;
    let mut remaining = length_bytes;
    let mut buffer = vec![0_u8; features::nix_cache::CACHE_NAR_CHUNK_BYTES];
    while remaining > 0 {
        assert!(remaining <= length_bytes);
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

pub(super) struct TempFileGuard {
    path: std::path::PathBuf,
}

impl TempFileGuard {
    pub(super) fn new(path: std::path::PathBuf) -> Self {
        Self { path }
    }

    fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.path));
    }
}

pub(super) struct VerifiedTempNar {
    file: std::fs::File,
    temp: TempFileGuard,
}

impl VerifiedTempNar {
    pub(super) fn lock(temp: TempFileGuard, file: std::fs::File) -> std::io::Result<Self> {
        file.lock_shared()?;
        Ok(Self { file, temp })
    }
}

struct StreamingZstdVerifier {
    decoder: zstd::stream::raw::Decoder<'static>,
    hasher: sha2::Sha256,
    buffer: Box<[u8]>,
    total_uncompressed: u64,
    expected_nar_size: u64,
    max_uncompressed_bytes: u64,
    finished_frame: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PushChunkOutcome {
    Continued,
    Aborted,
}

impl StreamingZstdVerifier {
    fn new(
        expected_nar_size: u64,
        max_uncompressed_bytes: u64,
    ) -> Result<Self, features::nix_cache::NarWriteError> {
        assert!(expected_nar_size > 0);
        assert!(expected_nar_size <= max_uncompressed_bytes);
        let decoder = zstd::stream::raw::Decoder::new().map_err(|error| {
            features::nix_cache::NarWriteError::InvalidData(format!("invalid zstd stream: {error}"))
        })?;
        Ok(Self {
            decoder,
            hasher: sha2::Sha256::new(),
            buffer: vec![0_u8; HASH_READ_BUFFER_BYTES].into_boxed_slice(),
            total_uncompressed: 0,
            expected_nar_size,
            max_uncompressed_bytes,
            finished_frame: false,
        })
    }

    fn push_chunk(
        &mut self,
        chunk: &[u8],
        aborted: &std::sync::atomic::AtomicBool,
    ) -> Result<PushChunkOutcome, features::nix_cache::NarWriteError> {
        assert_ne!(chunk, b"");
        assert!(chunk.len() <= features::nix_cache::UPLOAD_NAR_CHUNK_BYTES_MAX);
        let mut input = zstd::stream::raw::InBuffer::around(chunk);
        loop {
            if aborted.load(std::sync::atomic::Ordering::Acquire) {
                return Ok(PushChunkOutcome::Aborted);
            }
            if self.finished_frame {
                self.decoder.reinit().map_err(|error| {
                    features::nix_cache::NarWriteError::InvalidData(format!(
                        "decompressing uploaded NAR: {error}"
                    ))
                })?;
            }
            let previous = input.pos();
            let mut output = zstd::stream::raw::OutBuffer::around(&mut self.buffer[..]);
            let hint = self.decoder.run(&mut input, &mut output).map_err(|error| {
                features::nix_cache::NarWriteError::InvalidData(format!(
                    "decompressing uploaded NAR: {error}"
                ))
            })?;
            let written = output.pos();
            assert!(input.pos() >= previous);
            if written > 0 {
                assert!(written <= self.buffer.len());
                let written_u64 = u64::try_from(written).unwrap_or(u64::MAX);
                self.total_uncompressed = self.total_uncompressed.saturating_add(written_u64);
                if self.total_uncompressed > self.max_uncompressed_bytes {
                    return Err(features::nix_cache::NarWriteError::TooLarge {
                        size_bytes: self.total_uncompressed,
                        max_bytes: self.max_uncompressed_bytes,
                    });
                }
                if self.total_uncompressed > self.expected_nar_size {
                    return Err(features::nix_cache::NarWriteError::InvalidData(
                        "decompressed NAR exceeds declared nar_size".to_owned(),
                    ));
                }
                self.hasher.update(&self.buffer[..written]);
            }
            self.finished_frame = hint == 0;
            if input.pos() == chunk.len() {
                if self.finished_frame || written < self.buffer.len() {
                    break;
                }
            } else if input.pos() == previous && written == 0 {
                return Err(features::nix_cache::NarWriteError::InvalidData(
                    "zstd decoder made no progress".to_owned(),
                ));
            }
        }
        Ok(PushChunkOutcome::Continued)
    }

    fn finish(
        self,
        expected_nar_sha256: database::types::Sha256Digest,
    ) -> Result<(), features::nix_cache::NarWriteError> {
        if !self.finished_frame {
            return Err(features::nix_cache::NarWriteError::InvalidData(
                "truncated zstd stream".to_owned(),
            ));
        }
        if self.total_uncompressed != self.expected_nar_size {
            return Err(features::nix_cache::NarWriteError::InvalidData(format!(
                "decompressed NAR size {} does not match declared nar_size {}",
                self.total_uncompressed, self.expected_nar_size
            )));
        }
        assert_eq!(self.total_uncompressed, self.expected_nar_size);
        let digest: [u8; database::types::SHA256_BYTES] = self.hasher.finalize().into();
        if database::types::Sha256Digest::from(digest) != expected_nar_sha256 {
            return Err(features::nix_cache::NarWriteError::InvalidData(
                "decompressed NAR SHA-256 does not match declared nar_sha256".to_owned(),
            ));
        }
        Ok(())
    }
}

enum VerifyMessage {
    Chunk(std::sync::Arc<Vec<u8>>),
    Finish { chunks_sent: u32 },
}

enum NextUploadChunk {
    Item(features::nix_cache::NarUploadChunk),
    Closed,
    VerifierFailed,
}

enum WriterOutcome {
    Completed { storage: std::time::Duration, temp_file: std::fs::File },
    StoppedForVerifier,
}

enum VerifierOutcome {
    Verified(std::time::Duration),
    Aborted,
}

struct ThreadWaker(std::thread::Thread);

impl std::task::Wake for ThreadWaker {
    fn wake(self: std::sync::Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &std::sync::Arc<Self>) {
        self.0.unpark();
    }
}

struct VerifierFailureSignal<'a> {
    verifier_failed: &'a std::sync::atomic::AtomicBool,
    writer_thread: std::thread::Thread,
    armed: bool,
}

impl<'a> VerifierFailureSignal<'a> {
    fn new(
        verifier_failed: &'a std::sync::atomic::AtomicBool,
        writer_thread: std::thread::Thread,
    ) -> Self {
        Self { verifier_failed, writer_thread, armed: true }
    }

    fn disarm(&mut self) {
        assert!(self.armed);
        self.armed = false;
    }
}

impl Drop for VerifierFailureSignal<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.verifier_failed.store(true, std::sync::atomic::Ordering::Release);
            self.writer_thread.unpark();
        }
    }
}

struct WriterAbortSignal<'a> {
    writer_aborted: &'a std::sync::atomic::AtomicBool,
    armed: bool,
}

impl<'a> WriterAbortSignal<'a> {
    fn new(writer_aborted: &'a std::sync::atomic::AtomicBool) -> Self {
        Self { writer_aborted, armed: true }
    }

    fn disarm(&mut self) {
        assert!(self.armed);
        self.armed = false;
    }
}

impl Drop for WriterAbortSignal<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.writer_aborted.store(true, std::sync::atomic::Ordering::Release);
        }
    }
}

fn recv_chunk_or_abort(
    chunks: &mut tokio::sync::mpsc::Receiver<features::nix_cache::NarUploadChunk>,
    waker: &std::task::Waker,
    verifier_failed: &std::sync::atomic::AtomicBool,
) -> NextUploadChunk {
    let mut context = std::task::Context::from_waker(waker);
    loop {
        if verifier_failed.load(std::sync::atomic::Ordering::Acquire) {
            return NextUploadChunk::VerifierFailed;
        }
        match chunks.try_recv() {
            Ok(item) => return NextUploadChunk::Item(item),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                return NextUploadChunk::Closed;
            },
            Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {},
        }
        assert!(tokio::task::coop::has_budget_remaining());
        match chunks.poll_recv(&mut context) {
            std::task::Poll::Ready(Some(item)) => return NextUploadChunk::Item(item),
            std::task::Poll::Ready(None) => return NextUploadChunk::Closed,
            std::task::Poll::Pending => {
                if verifier_failed.load(std::sync::atomic::Ordering::Acquire) {
                    return NextUploadChunk::VerifierFailed;
                }
                std::thread::park();
            },
        }
    }
}

fn run_verifier_thread(
    mut verifier: StreamingZstdVerifier,
    nar_sha256: database::types::Sha256Digest,
    verify_init_elapsed: std::time::Duration,
    verify_rx: std::sync::mpsc::Receiver<VerifyMessage>,
    writer_thread: std::thread::Thread,
    verifier_failed: &std::sync::atomic::AtomicBool,
    writer_aborted: &std::sync::atomic::AtomicBool,
) -> Result<VerifierOutcome, features::nix_cache::NarWriteError> {
    let mut failure_signal = VerifierFailureSignal::new(verifier_failed, writer_thread);
    let verify_rx = verify_rx;
    let mut verification = verify_init_elapsed;
    let mut chunks_verified: u32 = 0;
    loop {
        if writer_aborted.load(std::sync::atomic::Ordering::Acquire) {
            failure_signal.disarm();
            return Ok(VerifierOutcome::Aborted);
        }
        match verify_rx.recv() {
            Ok(VerifyMessage::Chunk(chunk)) => {
                assert!(chunks_verified < features::nix_cache::UPLOAD_NAR_CHUNKS_MAX);
                chunks_verified += 1;
                let verify = std::time::Instant::now();
                let outcome = verifier.push_chunk(&chunk, writer_aborted);
                verification += verify.elapsed();
                match outcome? {
                    PushChunkOutcome::Continued => {},
                    PushChunkOutcome::Aborted => {
                        failure_signal.disarm();
                        return Ok(VerifierOutcome::Aborted);
                    },
                }
            },
            Ok(VerifyMessage::Finish { chunks_sent }) => {
                if writer_aborted.load(std::sync::atomic::Ordering::Acquire) {
                    failure_signal.disarm();
                    return Ok(VerifierOutcome::Aborted);
                }
                assert!(chunks_sent > 0);
                assert_eq!(chunks_verified, chunks_sent);
                assert!(chunks_verified <= features::nix_cache::UPLOAD_NAR_CHUNKS_MAX);
                let verify_finalize = std::time::Instant::now();
                let result = verifier.finish(nar_sha256);
                verification += verify_finalize.elapsed();
                result?;
                failure_signal.disarm();
                return Ok(VerifierOutcome::Verified(verification));
            },
            Err(_) => {
                failure_signal.disarm();
                return Ok(VerifierOutcome::Aborted);
            },
        }
    }
}

fn run_writer_loop(
    mut chunks: tokio::sync::mpsc::Receiver<features::nix_cache::NarUploadChunk>,
    mut temp_file: std::fs::File,
    expected_file_sha256: database::types::Sha256Digest,
    expected_file_size_u64: u64,
    allocation_elapsed: std::time::Duration,
    verify_tx: std::sync::mpsc::SyncSender<VerifyMessage>,
    waker: &std::task::Waker,
    verifier_failed: &std::sync::atomic::AtomicBool,
    writer_aborted: &std::sync::atomic::AtomicBool,
) -> Result<WriterOutcome, features::nix_cache::NarWriteError> {
    assert!(expected_file_size_u64 > 0);
    assert!(expected_file_size_u64 <= features::nix_cache::CACHE_NAR_BYTES_MAX);
    let verify_tx = verify_tx;
    let mut abort_signal = WriterAbortSignal::new(writer_aborted);
    let mut storage = allocation_elapsed;
    let mut file_hasher = sha2::Sha256::new();
    let mut chunks_received: u32 = 0;
    let mut total_compressed: u64 = 0;
    loop {
        let item = match recv_chunk_or_abort(&mut chunks, waker, verifier_failed) {
            NextUploadChunk::Item(item) => item,
            NextUploadChunk::Closed => {
                return Err(features::nix_cache::NarWriteError::Io(
                    "upload stream closed before completion".to_owned(),
                ));
            },
            NextUploadChunk::VerifierFailed => {
                abort_signal.disarm();
                return Ok(WriterOutcome::StoppedForVerifier);
            },
        };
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
                let shared_chunk = std::sync::Arc::new(chunk);
                if verify_tx
                    .send(VerifyMessage::Chunk(std::sync::Arc::clone(&shared_chunk)))
                    .is_err()
                {
                    abort_signal.disarm();
                    return Ok(WriterOutcome::StoppedForVerifier);
                }
                let write = std::time::Instant::now();
                temp_file
                    .write_all(&shared_chunk)
                    .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
                file_hasher.update(shared_chunk.as_slice());
                storage += write.elapsed();
            },
            features::nix_cache::NarUploadChunk::Finish => {
                break;
            },
        }
    }
    if total_compressed != expected_file_size_u64 {
        return Err(features::nix_cache::NarWriteError::InvalidData(format!(
            "uploaded {total_compressed} bytes, expected file_size {expected_file_size_u64}"
        )));
    }
    assert_eq!(total_compressed, expected_file_size_u64);
    assert!(chunks_received > 0);
    assert!(chunks_received <= features::nix_cache::UPLOAD_NAR_CHUNKS_MAX);
    if verify_tx.send(VerifyMessage::Finish { chunks_sent: chunks_received }).is_err() {
        abort_signal.disarm();
        return Ok(WriterOutcome::StoppedForVerifier);
    }
    let file_finalize = std::time::Instant::now();
    let file_digest: [u8; database::types::SHA256_BYTES] = file_hasher.finalize().into();
    storage += file_finalize.elapsed();
    if database::types::Sha256Digest::from(file_digest) != expected_file_sha256 {
        return Err(features::nix_cache::NarWriteError::InvalidData(
            "uploaded compressed NAR SHA-256 does not match declared file_sha256".to_owned(),
        ));
    }
    abort_signal.disarm();
    Ok(WriterOutcome::Completed { storage, temp_file })
}

fn receive_verified_nar(
    store: &LocalNarStore,
    nar_sha256: database::types::Sha256Digest,
    expected_nar_size: database::types::PositiveBigint,
    expected_file_sha256: database::types::Sha256Digest,
    expected_file_size: database::types::PositiveBigint,
    chunks: tokio::sync::mpsc::Receiver<features::nix_cache::NarUploadChunk>,
) -> Result<(VerifiedTempNar, features::nix_cache::NarTimings), features::nix_cache::NarWriteError>
{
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
    let (temp_path, temp_file) = store
        .allocate_temp_file()
        .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
    let guard = TempFileGuard::new(temp_path);
    let allocation_elapsed = allocation.elapsed();

    let verify_init = std::time::Instant::now();
    let verifier = StreamingZstdVerifier::new(
        expected_nar_size_u64,
        features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX,
    )?;
    let verify_init_elapsed = verify_init.elapsed();

    let writer_thread = std::thread::current();
    let waker = std::task::Waker::from(std::sync::Arc::new(ThreadWaker(writer_thread.clone())));
    let verifier_failed = std::sync::atomic::AtomicBool::new(false);
    let writer_aborted = std::sync::atomic::AtomicBool::new(false);

    let (storage, verification, temp_file) = std::thread::scope(|scope| {
        let (verify_tx, verify_rx) =
            std::sync::mpsc::sync_channel::<VerifyMessage>(VERIFIER_CHANNEL_CHUNKS);
        let verifier_failed_ref = &verifier_failed;
        let writer_aborted_ref = &writer_aborted;
        let verifier_handle = std::thread::Builder::new()
            .name("nar-verifier".to_owned())
            .spawn_scoped(scope, move || {
                run_verifier_thread(
                    verifier,
                    nar_sha256,
                    verify_init_elapsed,
                    verify_rx,
                    writer_thread,
                    verifier_failed_ref,
                    writer_aborted_ref,
                )
            })
            .map_err(|error| {
                features::nix_cache::NarWriteError::Io(format!(
                    "spawning NAR verifier thread: {error}"
                ))
            })?;

        let writer_result = run_writer_loop(
            chunks,
            temp_file,
            expected_file_sha256,
            expected_file_size_u64,
            allocation_elapsed,
            verify_tx,
            &waker,
            &verifier_failed,
            &writer_aborted,
        );

        let verification_result = verifier_handle.join().unwrap_or_else(|_| {
            Err(features::nix_cache::NarWriteError::Io("NAR verifier thread panicked".to_owned()))
        });
        match (writer_result, verification_result) {
            (
                Ok(WriterOutcome::Completed { storage, temp_file }),
                Ok(VerifierOutcome::Verified(verification)),
            ) => Ok((storage, verification, temp_file)),
            (Err(error), _) | (_, Err(error)) => Err(error),
            (
                Ok(WriterOutcome::StoppedForVerifier),
                Ok(VerifierOutcome::Verified(_) | VerifierOutcome::Aborted),
            ) => {
                unreachable!("writer stops for verifier only after verifier fails")
            },
            (Ok(WriterOutcome::Completed { .. }), Ok(VerifierOutcome::Aborted)) => {
                unreachable!("verifier cannot abort after writer completes without aborting")
            },
        }
    })?;

    let lock = std::time::Instant::now();
    let locked_temp = VerifiedTempNar::lock(guard, temp_file)
        .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
    let storage = storage + lock.elapsed();

    Ok((locked_temp, features::nix_cache::NarTimings { storage, verification }))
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
            tokio::task::spawn_blocking(move || {
                let (verified, timings) = receive_verified_nar(
                    &store,
                    nar_sha256,
                    expected_nar_size,
                    expected_file_sha256,
                    expected_file_size,
                    chunks,
                )?;
                let (placed, guard) = store
                    .place_locked_nar_from_temp(verified, &nar_sha256)
                    .map_err(|error| features::nix_cache::NarWriteError::Io(error.to_string()))?;
                let (file_sha256, file_size) = match placed {
                    PlacedNar::PlacedNew => (expected_file_sha256, expected_file_size),
                    PlacedNar::AlreadyExisted { file_sha256, file_size } => {
                        (file_sha256, file_size)
                    },
                };
                Ok(features::nix_cache::StagedNar {
                    timings,
                    guard: Box::new(guard),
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
    use sha2::Digest as _;
    use std::io::Write as _;

    fn read_self_io_rchar() -> Option<u64> {
        let content = std::fs::read_to_string("/proc/self/io").ok()?;
        for line in content.lines() {
            if let Some(value) = line.strip_prefix("rchar:") {
                return value.trim().parse::<u64>().ok();
            }
        }
        None
    }

    #[tokio::test]
    #[ignore = "benchmark"]
    async fn bench_receive_verified_nar_64mib() {
        let target_compressed_bytes: usize = 64 * 1024 * 1024;
        let mut raw = vec![0_u8; 64 * 1024 * 1024];
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        for chunk in raw.as_chunks_mut::<8>().0 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *chunk = state.to_le_bytes();
        }
        let compressed = zstd::stream::encode_all(raw.as_slice(), 1).unwrap();
        assert!(compressed.len() >= target_compressed_bytes);
        let nar_sha256 = sha256_digest(&raw);
        let file_sha256 = sha256_digest(&compressed);
        let expected_nar_size = positive_len(raw.len());
        let expected_file_size = positive_len(compressed.len());

        let root = std::env::temp_dir().join(format!("cache-bench-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let store_clone = store.clone();
        let rchar_before = read_self_io_rchar();
        let total_start = std::time::Instant::now();
        let writer = tokio::task::spawn_blocking(move || {
            super::receive_verified_nar(
                &store_clone,
                nar_sha256,
                expected_nar_size,
                file_sha256,
                expected_file_size,
                rx,
            )
        });

        let chunk_size = features::nix_cache::UPLOAD_NAR_CHUNK_BYTES_MAX;
        for slice in compressed.chunks(chunk_size) {
            tx.send(features::nix_cache::NarUploadChunk::Data(slice.to_vec())).await.unwrap();
            tokio::time::sleep(std::time::Duration::from_micros(500)).await;
        }
        let finish_sent = std::time::Instant::now();
        tx.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
        drop(tx);

        let (guard, timings) = writer.await.unwrap().unwrap();
        let post_finish = finish_sent.elapsed();
        let total_wall = total_start.elapsed();
        let rchar_after = read_self_io_rchar();
        let rchar_delta = rchar_before.zip(rchar_after).map(|(a, b)| b.saturating_sub(a));

        let report = format!(
            "BENCH compressed_bytes={} raw_bytes={} total_wall_ms={:.2} post_finish_ms={:.2} \
             storage_ms={:.2} verification_ms={:.2} rchar_delta={:?}\n",
            compressed.len(),
            raw.len(),
            total_wall.as_secs_f64() * 1000.0,
            post_finish.as_secs_f64() * 1000.0,
            timings.storage.as_secs_f64() * 1000.0,
            timings.verification.as_secs_f64() * 1000.0,
            rchar_delta,
        );
        std::io::stderr().write_all(report.as_bytes()).unwrap();

        drop(guard);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn sha256_digest(bytes: &[u8]) -> database::types::Sha256Digest {
        let digest: [u8; database::types::SHA256_BYTES] = sha2::Sha256::digest(bytes).into();
        database::types::Sha256Digest::from(digest)
    }

    fn positive_len(len: usize) -> database::types::PositiveBigint {
        database::types::PositiveBigint::try_from(i64::try_from(len).unwrap()).unwrap()
    }

    fn run_receive(
        store: &crate::cache::store::LocalNarStore,
        nar_sha256: database::types::Sha256Digest,
        expected_nar_size: database::types::PositiveBigint,
        expected_file_sha256: database::types::Sha256Digest,
        expected_file_size: database::types::PositiveBigint,
        chunks: Vec<Vec<u8>>,
    ) -> Result<
        (super::VerifiedTempNar, features::nix_cache::NarTimings),
        features::nix_cache::NarWriteError,
    > {
        let (tx, rx) = tokio::sync::mpsc::channel(chunks.len() + 2);
        for chunk in chunks {
            tx.try_send(features::nix_cache::NarUploadChunk::Data(chunk)).unwrap();
        }
        tx.try_send(features::nix_cache::NarUploadChunk::Finish).unwrap();
        drop(tx);
        super::receive_verified_nar(
            store,
            nar_sha256,
            expected_nar_size,
            expected_file_sha256,
            expected_file_size,
            rx,
        )
    }

    fn assert_tmp_dir_empty(root: &std::path::Path) {
        let tmp_dir = root.join("nar").join(".tmp");
        if tmp_dir.exists() {
            let entries: Vec<_> = std::fs::read_dir(&tmp_dir).unwrap().collect();
            assert!(entries.is_empty(), "expected nar/.tmp to be empty, found {entries:?}");
        }
    }

    #[test]
    fn receive_verified_nar_accepts_valid_single_and_multi_frame_streams() {
        let root = std::env::temp_dir().join(format!("cache-valid-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw_a = b"hello ".repeat(20_000);
        let raw_b = b"world!".repeat(15_000);
        let mut combined_raw = Vec::with_capacity(raw_a.len() + raw_b.len());
        combined_raw.extend_from_slice(&raw_a);
        combined_raw.extend_from_slice(&raw_b);

        let frame_a = zstd::stream::encode_all(raw_a.as_slice(), 3).unwrap();
        let frame_b = zstd::stream::encode_all(raw_b.as_slice(), 3).unwrap();
        let mut multi_frame = Vec::with_capacity(frame_a.len() + frame_b.len());
        multi_frame.extend_from_slice(&frame_a);
        multi_frame.extend_from_slice(&frame_b);

        for (raw, compressed, chunk_size) in [
            (&raw_a, &frame_a, 1),
            (&combined_raw, &multi_frame, frame_a.len()),
            (&combined_raw, &multi_frame, multi_frame.len()),
        ] {
            let chunks: Vec<Vec<u8>> = compressed.chunks(chunk_size).map(<[u8]>::to_vec).collect();
            let (guard, timings) = run_receive(
                &store,
                sha256_digest(raw),
                positive_len(raw.len()),
                sha256_digest(compressed),
                positive_len(compressed.len()),
                chunks,
            )
            .unwrap();
            assert!(timings.storage > std::time::Duration::ZERO);
            assert!(timings.verification > std::time::Duration::ZERO);
            drop(guard);
            assert_tmp_dir_empty(&root);
        }

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn receive_verified_nar_rejects_corrupt_stream_before_finish_and_cleans_temp() {
        let root = std::env::temp_dir().join(format!("cache-corrupt-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let bad_payload = b"not a valid zstd stream at all";
        let (tx, rx) = tokio::sync::mpsc::channel(1);
        let writer = tokio::task::spawn_blocking(move || {
            super::receive_verified_nar(
                &store,
                sha256_digest(b"expected-nar"),
                positive_len(12),
                sha256_digest(bad_payload),
                positive_len(bad_payload.len()),
                rx,
            )
        });

        tx.send(features::nix_cache::NarUploadChunk::Data(bad_payload.to_vec())).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), tx.closed()).await.unwrap();
        let result = writer.await.unwrap();
        assert!(matches!(result, Err(features::nix_cache::NarWriteError::InvalidData(_))));
        assert_tmp_dir_empty(&root);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn receive_verified_nar_rejects_mid_stream_corruption_closes_channel_and_cleans_temp() {
        let root = std::env::temp_dir().join(format!("cache-mid-corrupt-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let valid_raw = b"valid-prefix-payload-".repeat(8 * 1024);
        let valid_frame = zstd::stream::encode_all(valid_raw.as_slice(), 3).unwrap();
        let corrupt_chunk = b"corrupt-zstd-frame-bytes-mid-stream".repeat(16);
        let tail_chunk = b"unreached-tail-bytes".to_vec();
        let declared_file_len = valid_frame.len() + corrupt_chunk.len() + tail_chunk.len();

        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let writer = tokio::task::spawn_blocking(move || {
            super::receive_verified_nar(
                &store,
                sha256_digest(&valid_raw),
                positive_len(valid_raw.len() + 64),
                sha256_digest(b"declared-file-digest"),
                positive_len(declared_file_len),
                rx,
            )
        });

        tx.send(features::nix_cache::NarUploadChunk::Data(valid_frame)).await.unwrap();
        tx.send(features::nix_cache::NarUploadChunk::Data(corrupt_chunk)).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), tx.closed()).await.unwrap();
        let result = writer.await.unwrap();
        assert!(matches!(result, Err(features::nix_cache::NarWriteError::InvalidData(_))));
        assert_tmp_dir_empty(&root);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn receive_verified_nar_aborts_verifier_on_early_close_and_handles_backpressure() {
        let root = std::env::temp_dir().join(format!("cache-abort-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = vec![b'z'; 512 * 1024];
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let mut verifier =
            super::StreamingZstdVerifier::new(u64::try_from(raw.len()).unwrap(), u64::MAX).unwrap();
        let aborted = std::sync::atomic::AtomicBool::new(true);
        assert_eq!(
            verifier.push_chunk(&compressed, &aborted).unwrap(),
            super::PushChunkOutcome::Aborted
        );

        let chunk_count = super::VERIFIER_CHANNEL_CHUNKS + 8;
        let frame_raw = b"chunk-frame-data-".repeat(256);
        let frame = zstd::stream::encode_all(frame_raw.as_slice(), 3).unwrap();
        let declared_file_len = frame.len() * (chunk_count + 2);
        let declared_nar_len = frame_raw.len() * (chunk_count + 2);

        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let store_clone = store.clone();
        let writer = tokio::task::spawn_blocking(move || {
            super::receive_verified_nar(
                &store_clone,
                sha256_digest(b"unused-nar"),
                positive_len(declared_nar_len),
                sha256_digest(b"unused-file"),
                positive_len(declared_file_len),
                rx,
            )
        });
        for _ in 0..chunk_count {
            tx.send(features::nix_cache::NarUploadChunk::Data(frame.clone())).await.unwrap();
        }
        drop(tx);
        let result =
            tokio::time::timeout(std::time::Duration::from_secs(5), writer).await.unwrap().unwrap();
        assert!(matches!(result, Err(features::nix_cache::NarWriteError::Io(_))));
        assert_tmp_dir_empty(&root);

        let total_raw = frame_raw.repeat(chunk_count);
        let total_compressed = frame.repeat(chunk_count);
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let store_clone = store.clone();
        let expected_nar = sha256_digest(&total_raw);
        let expected_file = sha256_digest(&total_compressed);
        let expected_nar_size = positive_len(total_raw.len());
        let expected_file_size = positive_len(total_compressed.len());
        let writer = tokio::task::spawn_blocking(move || {
            super::receive_verified_nar(
                &store_clone,
                expected_nar,
                expected_nar_size,
                expected_file,
                expected_file_size,
                rx,
            )
        });
        for _ in 0..chunk_count {
            tx.send(features::nix_cache::NarUploadChunk::Data(frame.clone())).await.unwrap();
        }
        tx.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
        drop(tx);
        let (guard, timings) = tokio::time::timeout(std::time::Duration::from_secs(5), writer)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(timings.storage > std::time::Duration::ZERO);
        assert!(timings.verification > std::time::Duration::ZERO);
        drop(guard);
        assert_tmp_dir_empty(&root);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn receive_verified_nar_rejects_truncated_frame_even_when_uncompressed_size_matches() {
        let root = std::env::temp_dir().join(format!("cache-trunc-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = b"truncated frame checksum test payload";
        let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 3).unwrap();
        encoder.include_checksum(true).unwrap();
        encoder.write_all(raw).unwrap();
        let compressed = encoder.finish().unwrap();
        let truncated = &compressed[..compressed.len() - 2];

        let result = run_receive(
            &store,
            sha256_digest(raw),
            positive_len(raw.len()),
            sha256_digest(truncated),
            positive_len(truncated.len()),
            vec![truncated.to_vec()],
        );
        assert!(matches!(result, Err(features::nix_cache::NarWriteError::InvalidData(_))));
        assert_tmp_dir_empty(&root);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn receive_verified_nar_rejects_trailing_garbage_after_valid_frame() {
        let root = std::env::temp_dir().join(format!("cache-trailing-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = b"valid payload followed by trailing garbage";
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();

        for trailing in [b"x".as_slice(), b"trailing-garbage".as_slice()] {
            let mut with_trailing = compressed.clone();
            with_trailing.extend_from_slice(trailing);
            let result = run_receive(
                &store,
                sha256_digest(raw),
                positive_len(raw.len()),
                sha256_digest(&with_trailing),
                positive_len(with_trailing.len()),
                vec![compressed.clone(), trailing.to_vec()],
            );
            assert!(matches!(result, Err(features::nix_cache::NarWriteError::InvalidData(_))));
            assert_tmp_dir_empty(&root);
        }

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn receive_verified_nar_rejects_uncompressed_size_exceeding_expected_nar_size() {
        let root = std::env::temp_dir().join(format!("cache-oversize-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = vec![b'a'; 128 * 1024];
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let smaller_expected = positive_len(raw.len() - 1);

        let result = run_receive(
            &store,
            sha256_digest(&raw),
            smaller_expected,
            sha256_digest(&compressed),
            positive_len(compressed.len()),
            vec![compressed],
        );
        assert!(matches!(result, Err(features::nix_cache::NarWriteError::InvalidData(_))));
        assert_tmp_dir_empty(&root);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn streaming_verifier_and_receive_reject_uncompressed_size_exceeding_max_limit() {
        let root = std::env::temp_dir().join(format!("cache-max-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = vec![b'b'; 128 * 1024];
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let limit = u64::try_from(raw.len() - 1).unwrap();
        let mut verifier = super::StreamingZstdVerifier::new(limit, limit).unwrap();
        let aborted = std::sync::atomic::AtomicBool::new(false);
        let verifier_err = verifier.push_chunk(&compressed, &aborted).unwrap_err();
        assert!(matches!(
            verifier_err,
            features::nix_cache::NarWriteError::TooLarge { max_bytes, .. } if max_bytes == limit
        ));

        let too_large_declared = database::types::PositiveBigint::try_from(
            i64::try_from(features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX + 1).unwrap(),
        )
        .unwrap();
        let receive_err = run_receive(
            &store,
            sha256_digest(&raw),
            too_large_declared,
            sha256_digest(&compressed),
            positive_len(compressed.len()),
            vec![compressed],
        );
        assert!(matches!(
            receive_err,
            Err(features::nix_cache::NarWriteError::TooLarge {
                max_bytes: features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX,
                ..
            })
        ));
        assert_tmp_dir_empty(&root);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn receive_verified_nar_rejects_mismatched_nar_and_file_sha256() {
        let root = std::env::temp_dir().join(format!("cache-hash-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = b"payload for sha256 mismatch tests";
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let wrong_sha = sha256_digest(b"wrong digest");

        let bad_nar_sha = run_receive(
            &store,
            wrong_sha,
            positive_len(raw.len()),
            sha256_digest(&compressed),
            positive_len(compressed.len()),
            vec![compressed.clone()],
        );
        assert!(matches!(bad_nar_sha, Err(features::nix_cache::NarWriteError::InvalidData(_))));
        assert_tmp_dir_empty(&root);

        let bad_file_sha = run_receive(
            &store,
            sha256_digest(raw),
            positive_len(raw.len()),
            wrong_sha,
            positive_len(compressed.len()),
            vec![compressed],
        );
        assert!(matches!(bad_file_sha, Err(features::nix_cache::NarWriteError::InvalidData(_))));
        assert_tmp_dir_empty(&root);

        std::fs::remove_dir_all(root).unwrap();
    }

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

    #[tokio::test]
    async fn receive_and_store_nar_locks_placed_inode_without_store_lock() {
        use features::nix_cache::NarWriter as _;

        let root = std::env::temp_dir().join(format!("cache-inode-lock-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let exclusive_store_lock =
            store.lock(crate::cache::store::LockMode::Exclusive).await.unwrap();

        let raw = b"payload locked per inode without store lock";
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let nar_sha256 = sha256_digest(raw);
        let file_sha256 = sha256_digest(&compressed);
        let nar_size = positive_len(raw.len());
        let file_size = positive_len(compressed.len());

        let stage = |bytes: Vec<u8>| {
            let store = store.clone();
            async move {
                let (tx, rx) = tokio::sync::mpsc::channel(4);
                tx.send(features::nix_cache::NarUploadChunk::Data(bytes)).await.unwrap();
                tx.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
                drop(tx);
                store
                    .receive_and_store_nar(nar_sha256, nar_size, file_sha256, file_size, rx)
                    .await
                    .unwrap()
            }
        };

        let staged = stage(compressed.clone()).await;
        assert_eq!(staged.file_sha256, file_sha256);
        assert_eq!(staged.file_size, file_size);

        let path = store.nar_path(&nar_sha256);
        let probe = std::fs::File::open(&path).unwrap();
        assert!(matches!(probe.try_lock(), Err(std::fs::TryLockError::WouldBlock)));

        let duplicate = stage(compressed).await;
        assert_eq!(duplicate.file_sha256, file_sha256);
        assert_eq!(duplicate.file_size, file_size);
        drop(staged);
        assert!(matches!(probe.try_lock(), Err(std::fs::TryLockError::WouldBlock)));

        drop(duplicate);
        probe.try_lock().unwrap();
        drop(probe);
        drop(exclusive_store_lock);
        assert_tmp_dir_empty(&root);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn open_nar_retries_per_file_shared_lock_until_exclusive_lock_is_released() {
        use features::nix_cache::NarReader as _;

        let root = std::env::temp_dir().join(format!("cache-open-retry-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = b"payload for open_nar per-file lock retry";
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let nar_sha256 = sha256_digest(raw);
        store.write_compressed_nar_bytes(&nar_sha256, &compressed).unwrap();

        let path = store.nar_path(&nar_sha256);
        let exclusive = std::fs::File::open(&path).unwrap();
        exclusive.try_lock().unwrap();

        let releaser = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            drop(exclusive);
        });

        let expected_size = u64::try_from(compressed.len()).unwrap();
        let outcome = store
            .open_nar(
                &nar_sha256,
                expected_size,
                features::nix_cache::CACHE_NAR_BYTES_MAX,
                features::nix_cache::NarReadMode::Get { offset: 0 },
            )
            .await
            .unwrap();
        releaser.await.unwrap();

        let features::nix_cache::OpenNarOutcome::Opened(opened) = outcome else {
            panic!("expected NAR to open after exclusive lock released");
        };
        let features::nix_cache::NarBody::Stream { mut chunks, guard, .. } = opened.body else {
            panic!("expected streaming NAR body");
        };
        let mut received = Vec::new();
        while let Some(chunk) = chunks.recv().await {
            received.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(received, compressed);
        drop(guard);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn place_locked_nar_retries_when_existing_file_is_unlinked_while_locked() {
        use features::nix_cache::NarWriter as _;

        let root = std::env::temp_dir().join(format!("cache-place-race-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = b"payload for concurrent unlink during placement";
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let nar_sha256 = sha256_digest(raw);
        let file_sha256 = sha256_digest(&compressed);
        store.write_compressed_nar_bytes(&nar_sha256, b"stale-bytes").unwrap();

        let path = store.nar_path(&nar_sha256);
        let exclusive = std::fs::File::open(&path).unwrap();
        exclusive.try_lock().unwrap();

        let unlink_path = path.clone();
        let remover = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(25));
            std::fs::remove_file(&unlink_path).unwrap();
            drop(exclusive);
        });

        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tx.send(features::nix_cache::NarUploadChunk::Data(compressed.clone())).await.unwrap();
        tx.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
        drop(tx);
        let staged = store
            .receive_and_store_nar(
                nar_sha256,
                positive_len(raw.len()),
                file_sha256,
                positive_len(compressed.len()),
                rx,
            )
            .await
            .unwrap();
        remover.join().unwrap();

        assert_eq!(staged.file_sha256, file_sha256);
        assert_eq!(std::fs::read(&path).unwrap(), compressed);
        let probe = std::fs::File::open(&path).unwrap();
        assert!(matches!(probe.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
        drop(staged);
        probe.try_lock().unwrap();
        drop(probe);
        assert_tmp_dir_empty(&root);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn place_locked_nar_rejects_symlink_without_following_it() {
        use features::nix_cache::NarWriter as _;

        let root = std::env::temp_dir().join(format!("cache-symlink-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = b"payload colliding with symlink";
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let nar_sha256 = sha256_digest(raw);
        let file_sha256 = sha256_digest(&compressed);

        let target = root.join("outside-target");
        std::fs::write(&target, b"do-not-follow").unwrap();
        let path = store.nar_path(&nar_sha256);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();

        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tx.send(features::nix_cache::NarUploadChunk::Data(compressed.clone())).await.unwrap();
        tx.send(features::nix_cache::NarUploadChunk::Finish).await.unwrap();
        drop(tx);
        let err = store
            .receive_and_store_nar(
                nar_sha256,
                positive_len(raw.len()),
                file_sha256,
                positive_len(compressed.len()),
                rx,
            )
            .await
            .err()
            .unwrap();
        assert!(matches!(err, features::nix_cache::NarWriteError::Io(_)));
        assert_tmp_dir_empty(&root);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lock_existing_nar_locks_present_file_and_handles_concurrent_unlink() {
        let root =
            std::env::temp_dir().join(format!("cache-lock-existing-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();

        let raw = b"payload for lock_existing_nar";
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let nar_sha256 = sha256_digest(raw);
        assert!(store.lock_existing_nar(&nar_sha256).unwrap().is_none());

        store.write_compressed_nar_bytes(&nar_sha256, &compressed).unwrap();
        let guard = store.lock_existing_nar(&nar_sha256).unwrap().unwrap();
        let path = store.nar_path(&nar_sha256);
        let probe = std::fs::File::open(&path).unwrap();
        assert!(matches!(probe.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
        drop(guard);

        probe.try_lock().unwrap();
        let unlink_path = path.clone();
        let remover = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(25));
            std::fs::remove_file(&unlink_path).unwrap();
            drop(probe);
        });
        assert!(store.lock_existing_nar(&nar_sha256).unwrap().is_none());
        remover.join().unwrap();

        std::fs::remove_dir_all(root).unwrap();
    }
}
