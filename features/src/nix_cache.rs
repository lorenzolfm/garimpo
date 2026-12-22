use base64::Engine as _;
use ed25519_dalek::Signer as _;
use std::fmt::Write as _;

pub const CACHE_INFO_BYTES_MAX: usize = 1_024;
pub const CACHE_NARINFO_BYTES_MAX: usize = 1_048_576;
pub const CACHE_NAR_BYTES_MAX: u64 = 4 * 1024 * 1024 * 1024;
pub const CACHE_NAR_UNCOMPRESSED_BYTES_MAX: u64 = 16 * 1024 * 1024 * 1024;
pub const CACHE_NAR_CHUNK_BYTES: usize = 64 * 1024;
pub const CACHE_HANDLER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
pub const CACHE_NAR_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
pub const CACHE_NAR_TRANSFER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);
pub const ED25519_SEED_BYTES: usize = 32;
pub const QUERY_MISSING_PATHS_PER_REQUEST_MAX: usize = 1_024;
pub const QUERY_MISSING_PATHS_PER_RUN_MAX: u32 = 65_536;
pub const UPLOAD_NAR_CHUNK_BYTES_MAX: usize = 256 * 1024;
pub const UPLOAD_NAR_CHUNKS_MAX: u32 = 131_072;
pub const UPLOAD_PATHS_PER_RUN_MAX: u32 = 65_536;
pub const UPLOAD_BYTES_PER_RUN_MAX: u64 = 32 * 1024 * 1024 * 1024;
pub const UPLOAD_NAR_CHUNK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
pub const RUN_UPLOAD_TRACKER_CAPACITY_MAX: usize = 4_096;

const _: () = assert!(CACHE_INFO_BYTES_MAX > 0);
const _: () = assert!(CACHE_NARINFO_BYTES_MAX > CACHE_INFO_BYTES_MAX);
const _: () = assert!(CACHE_NAR_BYTES_MAX <= CACHE_NAR_UNCOMPRESSED_BYTES_MAX);
const _: () = assert!(CACHE_NAR_CHUNK_BYTES > 0);
const _: () = assert!(!CACHE_HANDLER_TIMEOUT.is_zero());
const _: () = assert!(!CACHE_NAR_READ_TIMEOUT.is_zero());
const _: () = assert!(CACHE_NAR_TRANSFER_TIMEOUT.as_secs() >= CACHE_NAR_READ_TIMEOUT.as_secs());
const _: () = assert!(ED25519_SEED_BYTES == 32);
const _: () = assert!(QUERY_MISSING_PATHS_PER_REQUEST_MAX == 1_024);
const _: () = assert!(database::queries::nix_cache::QUERY_MISSING_PATHS_MAX == 1_024);
const _: () = assert!(QUERY_MISSING_PATHS_PER_RUN_MAX >= 1_024);
const _: () = assert!(UPLOAD_NAR_CHUNK_BYTES_MAX > 0);
const _: () = assert!(UPLOAD_NAR_CHUNKS_MAX > 0);
const _: () = assert!(UPLOAD_PATHS_PER_RUN_MAX > 0);
const _: () = assert!(UPLOAD_BYTES_PER_RUN_MAX >= CACHE_NAR_BYTES_MAX);
const _: () = assert!(!UPLOAD_NAR_CHUNK_TIMEOUT.is_zero());
const _: () = assert!(CACHE_NAR_TRANSFER_TIMEOUT.as_secs() >= UPLOAD_NAR_CHUNK_TIMEOUT.as_secs());
const _: () = assert!(RUN_UPLOAD_TRACKER_CAPACITY_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NarReadMode {
    Get,
    Head,
}

pub enum NarBody {
    Empty,
    Stream {
        chunks: tokio::sync::mpsc::Receiver<Result<Vec<u8>, std::io::Error>>,
        guard: StoreGuard,
    },
}

pub struct OpenedNar {
    pub size_bytes: u64,
    pub body: NarBody,
}

#[must_use]
pub enum OpenNarOutcome {
    Opened(OpenedNar),
    NotFound,
}

#[derive(Debug)]
pub enum NarStoreError {
    TooLarge { size_bytes: u64, max_bytes: u64 },
    SizeMismatch { expected_bytes: u64, actual_bytes: u64 },
    Missing { nar_sha256: String },
    Io(String),
}

impl std::fmt::Display for NarStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { size_bytes, max_bytes } => {
                write!(formatter, "NAR size {size_bytes} bytes exceeds maximum {max_bytes}")
            },
            Self::SizeMismatch { expected_bytes, actual_bytes } => write!(
                formatter,
                "NAR file size {actual_bytes} bytes does not match expected {expected_bytes} bytes"
            ),
            Self::Missing { nar_sha256 } => {
                write!(formatter, "NAR file {nar_sha256} is referenced in database but missing")
            },
            Self::Io(message) => write!(formatter, "NAR store I/O error: {message}"),
        }
    }
}

impl std::error::Error for NarStoreError {}

pub type StoreGuard = Box<dyn Send + Sync>;

pub trait NarReader: Send + Sync + 'static {
    fn read_guard(
        &self,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<StoreGuard, NarStoreError>> + Send + '_>>;

    fn open_nar<'a>(
        &'a self,
        nar_sha256: &'a database::types::Sha256Digest,
        expected_size_bytes: u64,
        max_size_bytes: u64,
        mode: NarReadMode,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<OpenNarOutcome, NarStoreError>> + Send + 'a>>;
}

#[derive(Debug)]
pub enum NarUploadChunk {
    Data(Vec<u8>),
    Finish,
}

pub struct NarTimings {
    pub storage: std::time::Duration,
    pub verification: std::time::Duration,
}

pub struct StagedNar {
    pub timings: NarTimings,
    pub guard: StoreGuard,
    pub file_sha256: database::types::Sha256Digest,
    pub file_size: database::types::PositiveBigint,
}

#[derive(Debug)]
pub enum NarWriteError {
    InvalidData(String),
    TooLarge { size_bytes: u64, max_bytes: u64 },
    Io(String),
}

impl std::fmt::Display for NarWriteError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidData(message) => write!(formatter, "invalid NAR upload: {message}"),
            Self::TooLarge { size_bytes, max_bytes } => {
                write!(
                    formatter,
                    "uploaded NAR size {size_bytes} bytes exceeds maximum {max_bytes}"
                )
            },
            Self::Io(message) => write!(formatter, "NAR store write error: {message}"),
        }
    }
}

impl std::error::Error for NarWriteError {}

pub trait NarWriter: Send + Sync + 'static {
    fn receive_and_store_nar<'a>(
        &'a self,
        nar_sha256: database::types::Sha256Digest,
        expected_nar_size: database::types::PositiveBigint,
        expected_file_sha256: database::types::Sha256Digest,
        expected_file_size: database::types::PositiveBigint,
        chunks: tokio::sync::mpsc::Receiver<NarUploadChunk>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<StagedNar, NarWriteError>> + Send + 'a>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunUploadLimits {
    pub max_queried_paths: u32,
    pub max_uploaded_paths: u32,
    pub max_uploaded_bytes: u64,
}

impl Default for RunUploadLimits {
    fn default() -> Self {
        Self {
            max_queried_paths: QUERY_MISSING_PATHS_PER_RUN_MAX,
            max_uploaded_paths: UPLOAD_PATHS_PER_RUN_MAX,
            max_uploaded_bytes: UPLOAD_BYTES_PER_RUN_MAX,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunUploadLimitExceeded {
    QueriedPaths { attempted: u32, max: u32 },
    UploadedPaths { attempted: u32, max: u32 },
    UploadedBytes { attempted: u64, max: u64 },
}

impl std::fmt::Display for RunUploadLimitExceeded {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::QueriedPaths { attempted, max } => {
                write!(formatter, "run queried {attempted} store paths, exceeding limit {max}")
            },
            Self::UploadedPaths { attempted, max } => {
                write!(formatter, "run uploaded {attempted} store paths, exceeding limit {max}")
            },
            Self::UploadedBytes { attempted, max } => {
                write!(formatter, "run uploaded {attempted} bytes, exceeding limit {max}")
            },
        }
    }
}

impl std::error::Error for RunUploadLimitExceeded {}

#[derive(Debug, Default, Clone, Copy)]
struct RunUploadUsage {
    generation: u64,
    queried_paths: u32,
    uploaded_paths: u32,
    uploaded_bytes: u64,
}

#[derive(Debug)]
struct RunUploadTracker {
    usage: std::collections::BTreeMap<database::types::RunId, RunUploadUsage>,
    order: std::collections::VecDeque<database::types::RunId>,
    capacity: usize,
    next_generation: u64,
}

impl RunUploadTracker {
    fn new(capacity: usize) -> Self {
        assert!(capacity > 0);
        Self {
            usage: std::collections::BTreeMap::new(),
            order: std::collections::VecDeque::with_capacity(capacity.min(256)),
            capacity,
            next_generation: 0,
        }
    }

    fn entry_mut(&mut self, run_id: database::types::RunId) -> &mut RunUploadUsage {
        if !self.usage.contains_key(&run_id) {
            if self.order.len() == self.capacity
                && let Some(oldest) = self.order.pop_front()
            {
                let removed = self.usage.remove(&oldest);
                assert!(removed.is_some());
            }
            self.next_generation = self.next_generation.checked_add(1).unwrap_or_else(|| {
                unreachable!("u64 generation counter does not wrap in process lifetime")
            });
            let previous = self.usage.insert(
                run_id,
                RunUploadUsage {
                    generation: self.next_generation,
                    queried_paths: 0,
                    uploaded_paths: 0,
                    uploaded_bytes: 0,
                },
            );
            assert!(previous.is_none());
            self.order.push_back(run_id);
        }
        assert_eq!(self.usage.len(), self.order.len());
        assert!(self.usage.len() <= self.capacity);
        self.usage
            .get_mut(&run_id)
            .unwrap_or_else(|| unreachable!("inserted run_id must be present"))
    }
}

#[derive(Debug)]
pub struct RunUploadLimiter {
    limits: RunUploadLimits,
    tracker: std::sync::Mutex<RunUploadTracker>,
}

impl Default for RunUploadLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl RunUploadLimiter {
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(RunUploadLimits::default(), RUN_UPLOAD_TRACKER_CAPACITY_MAX)
    }

    #[must_use]
    pub fn with_limits(limits: RunUploadLimits, capacity: usize) -> Self {
        assert!(capacity > 0);
        Self { limits, tracker: std::sync::Mutex::new(RunUploadTracker::new(capacity)) }
    }

    fn record_query_paths(
        &self,
        run_id: database::types::RunId,
        path_count: u32,
    ) -> Result<(), RunUploadLimitExceeded> {
        let mut guard = self.tracker.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let usage = guard.entry_mut(run_id);
        let next = usage.queried_paths.saturating_add(path_count);
        if next > self.limits.max_queried_paths {
            return Err(RunUploadLimitExceeded::QueriedPaths {
                attempted: next,
                max: self.limits.max_queried_paths,
            });
        }
        usage.queried_paths = next;
        assert!(usage.queried_paths <= self.limits.max_queried_paths);
        Ok(())
    }

    pub fn reserve_upload(
        self: &std::sync::Arc<Self>,
        run_id: database::types::RunId,
        file_size: u64,
    ) -> Result<RunUploadReservation, RunUploadLimitExceeded> {
        let mut guard = self.tracker.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let usage = guard.entry_mut(run_id);
        let next_paths = usage.uploaded_paths.saturating_add(1);
        if next_paths > self.limits.max_uploaded_paths {
            return Err(RunUploadLimitExceeded::UploadedPaths {
                attempted: next_paths,
                max: self.limits.max_uploaded_paths,
            });
        }
        let next_bytes = usage.uploaded_bytes.saturating_add(file_size);
        if next_bytes > self.limits.max_uploaded_bytes {
            return Err(RunUploadLimitExceeded::UploadedBytes {
                attempted: next_bytes,
                max: self.limits.max_uploaded_bytes,
            });
        }
        usage.uploaded_paths = next_paths;
        usage.uploaded_bytes = next_bytes;
        let generation = usage.generation;
        assert!(usage.uploaded_paths <= self.limits.max_uploaded_paths);
        assert!(usage.uploaded_bytes <= self.limits.max_uploaded_bytes);
        drop(guard);
        Ok(RunUploadReservation {
            limiter: std::sync::Arc::clone(self),
            run_id,
            generation,
            file_size,
            committed: false,
        })
    }

    fn release_reservation(&self, run_id: database::types::RunId, generation: u64, file_size: u64) {
        let mut guard = self.tracker.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(usage) = guard.usage.get_mut(&run_id)
            && usage.generation == generation
        {
            assert!(usage.uploaded_paths >= 1);
            assert!(usage.uploaded_bytes >= file_size);
            usage.uploaded_paths -= 1;
            usage.uploaded_bytes -= file_size;
        }
    }
}

#[derive(Debug)]
pub struct RunUploadReservation {
    limiter: std::sync::Arc<RunUploadLimiter>,
    run_id: database::types::RunId,
    generation: u64,
    file_size: u64,
    committed: bool,
}

impl RunUploadReservation {
    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for RunUploadReservation {
    fn drop(&mut self) {
        if !self.committed {
            self.limiter.release_reservation(self.run_id, self.generation, self.file_size);
        }
    }
}

#[must_use]
pub fn is_trusted_for_cache_push(
    project: &database::queries::ci_projects::Project,
    run: &database::queries::ci_runs::RunRecord,
) -> bool {
    project.enabled
        && matches!(run.trigger, database::queries::ci_runs::RecordedRunTrigger::Push { .. })
        && run.ref_name.as_str().strip_prefix("refs/heads/").is_some_and(|branch| {
            branch == &*project.default_branch
                || project.cache_push_branches.as_slice().iter().any(|allowed| allowed == branch)
        })
}

#[must_use]
pub fn cache_push_target<'a>(
    project: &'a database::queries::ci_projects::Project,
    run: &database::queries::ci_runs::RunRecord,
) -> Option<&'a database::types::nix_cache::NixCacheName> {
    let cache_name = project.cache_name.as_ref()?;
    is_trusted_for_cache_push(project, run).then_some(cache_name)
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryMissingPathsOutcome {
    Missing {
        run_id: database::types::RunId,
        missing_store_paths: Vec<database::types::nix_cache::NixStorePath>,
    },
    JobNotFound,
    NotAllowed(&'static str),
    LimitExceeded(RunUploadLimitExceeded),
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorizeUploadOutcome {
    Authorized { run_id: database::types::RunId, cache_id: Option<database::types::NixCacheId> },
    AlreadyPresent { run_id: database::types::RunId },
    LimitExceeded(RunUploadLimitExceeded),
    JobNotFound,
    NotAllowed(&'static str),
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordUploadedNarinfoOutcome {
    Inserted,
    AlreadyPresent,
    NarMetadataMismatch,
    JobNotFound,
    NotAllowed(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordUploadedNarinfoInput {
    pub worker_id: database::types::WorkerId,
    pub job_id: database::types::JobId,
    pub lease_id: database::types::LeaseId,
    pub cache_name: database::types::nix_cache::NixCacheName,
    pub existing_cache_id: Option<database::types::NixCacheId>,
    pub store_path: database::types::nix_cache::NixStorePath,
    pub nar_sha256: database::types::Sha256Digest,
    pub nar_size: database::types::PositiveBigint,
    pub file_sha256: database::types::Sha256Digest,
    pub file_size: database::types::PositiveBigint,
    pub compression: database::types::nix_cache::NixNarCompression,
    pub deriver: Option<database::types::nix_cache::NixDeriverName>,
    pub references_basenames: database::types::nix_cache::NixReferences,
    pub signatures: database::types::nix_cache::NixSignatures,
    pub ca: Option<database::types::nix_cache::NixCa>,
}

#[derive(Debug)]
pub enum Error {
    Database(database::Error),
    Seal(seal::SealError),
    Open(seal::OpenError),
    Random(getrandom::Error),
    CorruptSigningKey(&'static str),
    ResponseTooLarge { bytes: usize, max: usize },
    Store(NarStoreError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => std::fmt::Display::fmt(error, formatter),
            Self::Seal(error) => write!(formatter, "sealing cache signing key: {error}"),
            Self::Open(error) => write!(formatter, "opening cache signing key: {error}"),
            Self::Random(error) => write!(formatter, "generating cache signing key: {error}"),
            Self::CorruptSigningKey(reason) => write!(formatter, "corrupt signing key: {reason}"),
            Self::ResponseTooLarge { bytes, max } => {
                write!(formatter, "rendered response is {bytes} bytes, exceeding limit {max}")
            },
            Self::Store(error) => std::fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for Error {}

impl From<database::Error> for Error {
    fn from(error: database::Error) -> Self {
        Self::Database(error)
    }
}

impl From<NarStoreError> for Error {
    fn from(error: NarStoreError) -> Self {
        Self::Store(error)
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheInfoOutcome {
    Found(String),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublicKeyOutcome {
    Found(String),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NarinfoOutcome {
    Found(String),
    NotFound,
}

#[must_use]
pub enum NarDownloadOutcome {
    Found(OpenedNar),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorePathPresenceOutcome {
    Present,
    Missing,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExistingNarOutcome {
    Found(database::queries::nix_cache::NixCacheNarRow),
    Missing,
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordNarinfoOutcome {
    Inserted,
    AlreadyPresent,
    NarMetadataMismatch,
}

impl From<database::queries::nix_cache::RecordNarinfoOutcome> for RecordNarinfoOutcome {
    fn from(outcome: database::queries::nix_cache::RecordNarinfoOutcome) -> Self {
        match outcome {
            database::queries::nix_cache::RecordNarinfoOutcome::Inserted => Self::Inserted,
            database::queries::nix_cache::RecordNarinfoOutcome::AlreadyPresent => {
                Self::AlreadyPresent
            },
            database::queries::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch => {
                Self::NarMetadataMismatch
            },
        }
    }
}

#[must_use]
pub fn format_public_key(
    name: &database::types::nix_cache::NixCacheName,
    public_key: &database::types::nix_cache::Ed25519PublicKey,
) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(public_key.as_bytes());
    format!("{name}:{encoded}")
}

fn fmt_infallible(result: std::fmt::Result) {
    result.unwrap_or_else(|_| unreachable!("writing to String is infallible"));
}

#[must_use]
pub fn narinfo_fingerprint(
    store_path: &database::types::nix_cache::NixStorePath,
    nar_sha256: &database::types::Sha256Digest,
    nar_size: database::types::PositiveBigint,
    references: &database::types::nix_cache::NixReferences,
) -> String {
    let nar_hash_b32 = database::types::nix_cache::encode_nixbase32_sha256(nar_sha256);
    let refs = references.as_slice();
    let mut out =
        String::with_capacity(2 + store_path.len() + 8 + nar_hash_b32.len() + 24 + refs.len() * 64);
    fmt_infallible(write!(out, "1;{store_path};sha256:{nar_hash_b32};{};", *nar_size));
    for (index, reference) in refs.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(database::types::nix_cache::NIX_STORE_PREFIX);
        out.push_str(reference.as_str());
    }
    out
}

#[must_use]
pub fn sign_fingerprint(
    key_name: &database::types::nix_cache::NixCacheName,
    signing_key: &ed25519_dalek::SigningKey,
    fingerprint: &str,
) -> String {
    let signature = signing_key.sign(fingerprint.as_bytes());
    let encoded = base64::engine::general_purpose::STANDARD.encode(signature.to_bytes());
    format!("{key_name}:{encoded}")
}

pub fn verify_nix_signature(
    public_key_text: &str,
    fingerprint: &str,
    signature_text: &str,
) -> Result<(), &'static str> {
    let (pub_name, pub_b64) =
        public_key_text.split_once(':').ok_or("public key must be <name>:<base64>")?;
    let (sig_name, sig_b64) =
        signature_text.split_once(':').ok_or("signature must be <name>:<base64>")?;
    if pub_name.is_empty() || pub_name != sig_name {
        return Err("signature key name does not match public key name");
    }
    let pub_bytes = base64::engine::general_purpose::STANDARD
        .decode(pub_b64)
        .map_err(|_| "invalid base64 in public key")?;
    let pub_array: [u8; ed25519_dalek::PUBLIC_KEY_LENGTH] =
        pub_bytes.try_into().map_err(|_| "public key must be 32 bytes")?;
    let verifying_key = ed25519_dalek::VerifyingKey::from_bytes(&pub_array)
        .map_err(|_| "invalid Ed25519 public key")?;
    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(sig_b64)
        .map_err(|_| "invalid base64 in signature")?;
    let sig_array: [u8; ed25519_dalek::SIGNATURE_LENGTH] =
        sig_bytes.try_into().map_err(|_| "signature must be 64 bytes")?;
    let signature = ed25519_dalek::Signature::from_bytes(&sig_array);
    verifying_key
        .verify_strict(fingerprint.as_bytes(), &signature)
        .map_err(|_| "Ed25519 signature verification failed")
}

pub fn parse_nix_sha256(
    text: &str,
) -> Result<database::types::Sha256Digest, database::types::nix_cache::NixCacheValueError> {
    if let Some(b64) = text.strip_prefix("sha256-") {
        let decoded = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| {
            database::types::nix_cache::NixCacheValueError::new("invalid base64 in SRI sha256")
        })?;
        return database::types::Sha256Digest::try_from(decoded).map_err(|_| {
            database::types::nix_cache::NixCacheValueError::new(
                "SRI sha256 must decode to 32 bytes",
            )
        });
    }
    if let Some(rest) = text.strip_prefix("sha256:") {
        if rest.len() == database::types::nix_cache::NIX_BASE32_SHA256_LEN {
            return database::types::nix_cache::decode_nixbase32_sha256(rest);
        }
        if rest.len() == database::types::nix_cache::NIX_HEX_SHA256_LEN {
            return database::types::nix_cache::decode_hex_sha256(rest);
        }
        return Err(database::types::nix_cache::NixCacheValueError::new(
            "sha256:<hash> must be 52 Nix base32 chars or 64 hex chars",
        ));
    }
    Err(database::types::nix_cache::NixCacheValueError::new(
        "hash must start with 'sha256-' or 'sha256:'",
    ))
}

fn unseal_signing_key(
    cipher: &impl seal::Open,
    sealed: &database::types::SealedBytea<seal::Sensitive>,
    expected_public_key: &database::types::nix_cache::Ed25519PublicKey,
) -> Result<ed25519_dalek::SigningKey, Error> {
    let opened = zeroize::Zeroizing::new(
        cipher.open::<seal::Sensitive, Vec<u8>, _>(sealed).map_err(Error::Open)?,
    );
    let seed: zeroize::Zeroizing<[u8; ED25519_SEED_BYTES]> = zeroize::Zeroizing::new(
        opened
            .as_slice()
            .try_into()
            .map_err(|_| Error::CorruptSigningKey("sealed Ed25519 seed is not 32 bytes"))?,
    );
    let signing_key = ed25519_dalek::SigningKey::from_bytes(&seed);
    if signing_key.verifying_key().as_bytes() != expected_public_key.as_bytes() {
        return Err(Error::CorruptSigningKey(
            "sealed Ed25519 seed does not match stored public key",
        ));
    }
    Ok(signing_key)
}

pub(crate) fn render_cache_info(
    priority: database::types::PositiveInteger,
) -> Result<String, Error> {
    let rendered = format!(
        "StoreDir: {}\nWantMassQuery: 1\nPriority: {}\n",
        database::types::nix_cache::NIX_STORE_DIR,
        *priority,
    );
    if rendered.len() > CACHE_INFO_BYTES_MAX {
        return Err(Error::ResponseTooLarge { bytes: rendered.len(), max: CACHE_INFO_BYTES_MAX });
    }
    Ok(rendered)
}

pub(crate) struct Narinfo<'a> {
    pub(crate) store_path: &'a database::types::nix_cache::NixStorePath,
    pub(crate) nar: &'a database::queries::nix_cache::NixCacheNarRow,
    pub(crate) references: &'a database::types::nix_cache::NixReferences,
    pub(crate) deriver: Option<&'a database::types::nix_cache::NixDeriverName>,
    pub(crate) signatures: &'a [&'a str],
    pub(crate) ca: Option<&'a database::types::nix_cache::NixCa>,
}

pub(crate) fn render_narinfo(narinfo: &Narinfo<'_>) -> Result<String, Error> {
    let Narinfo { store_path, nar, references, deriver, signatures, ca } = narinfo;
    let nar_hash_b32 = database::types::nix_cache::encode_nixbase32_sha256(&nar.nar_sha256);
    let file_hash_b32 = database::types::nix_cache::encode_nixbase32_sha256(&nar.file_sha256);
    let mut rendered = String::with_capacity(512);
    fmt_infallible(writeln!(rendered, "StorePath: {store_path}"));
    fmt_infallible(writeln!(
        rendered,
        "URL: nar/{nar_hash_b32}.{}",
        nar.compression.file_extension()
    ));
    fmt_infallible(writeln!(rendered, "Compression: {}", nar.compression));
    fmt_infallible(writeln!(rendered, "FileHash: sha256:{file_hash_b32}"));
    fmt_infallible(writeln!(rendered, "FileSize: {}", *nar.file_size));
    fmt_infallible(writeln!(rendered, "NarHash: sha256:{nar_hash_b32}"));
    fmt_infallible(writeln!(rendered, "NarSize: {}", *nar.nar_size));
    rendered.push_str("References:");
    let refs = references.as_slice();
    if refs.is_empty() {
        rendered.push_str(" \n");
    } else {
        for reference in refs {
            rendered.push(' ');
            rendered.push_str(reference.as_str());
        }
        rendered.push('\n');
    }
    if let Some(deriver) = deriver {
        fmt_infallible(writeln!(rendered, "Deriver: {deriver}"));
    }
    for signature in *signatures {
        fmt_infallible(writeln!(rendered, "Sig: {signature}"));
    }
    if let Some(ca) = ca {
        fmt_infallible(writeln!(rendered, "CA: {ca}"));
    }
    if rendered.len() > CACHE_NARINFO_BYTES_MAX {
        return Err(Error::ResponseTooLarge {
            bytes: rendered.len(),
            max: CACHE_NARINFO_BYTES_MAX,
        });
    }
    Ok(rendered)
}

fn render_signed_narinfo(
    record: &database::queries::nix_cache::NarinfoRecord,
    signing_key: &ed25519_dalek::SigningKey,
) -> Result<String, Error> {
    let fingerprint = narinfo_fingerprint(
        &record.narinfo.store_path,
        &record.nar.nar_sha256,
        record.nar.nar_size,
        &record.narinfo.references_basenames,
    );
    let cache_signature = sign_fingerprint(&record.cache.name, signing_key, &fingerprint);
    let mut signatures = vec![cache_signature.as_str()];
    signatures.extend(
        record
            .narinfo
            .signatures
            .as_slice()
            .iter()
            .map(database::types::nix_cache::NixSignature::as_str)
            .filter(|stored| *stored != cache_signature),
    );
    render_narinfo(&Narinfo {
        store_path: &record.narinfo.store_path,
        nar: &record.nar,
        references: &record.narinfo.references_basenames,
        deriver: record.narinfo.deriver.as_ref(),
        signatures: &signatures,
        ca: record.narinfo.ca.as_ref(),
    })
}

pub async fn ensure_cache(
    pool: &database::Pool,
    cipher: &impl seal::Seal,
    name: &database::types::nix_cache::NixCacheName,
) -> Result<database::queries::nix_cache::NixCacheRow, Error> {
    let mut seed = zeroize::Zeroizing::new([0_u8; ED25519_SEED_BYTES]);
    getrandom::fill(&mut *seed).map_err(Error::Random)?;
    let key = ed25519_dalek::SigningKey::from_bytes(&seed);
    ensure_cache_with_key(pool, cipher, name, &key).await
}

pub struct BootstrapKey {
    name: database::types::nix_cache::NixCacheName,
    key: ed25519_dalek::SigningKey,
}

impl BootstrapKey {
    pub fn parse(secret: &str) -> Result<Self, Error> {
        let invalid = || Error::CorruptSigningKey("expected a Nix Ed25519 secret key");
        let (name, encoded) = secret.trim_end().split_once(':').ok_or_else(invalid)?;
        let name = database::types::nix_cache::NixCacheName::parse(name).map_err(|_| invalid())?;
        let mut bytes = zeroize::Zeroizing::new([0_u8; ed25519_dalek::KEYPAIR_LENGTH]);
        let len = base64::engine::general_purpose::STANDARD
            .decode_slice(encoded, &mut *bytes)
            .map_err(|_| invalid())?;
        if len != bytes.len() {
            return Err(invalid());
        }
        let key = ed25519_dalek::SigningKey::from_keypair_bytes(&bytes).map_err(|_| invalid())?;
        Ok(Self { name, key })
    }

    #[must_use]
    pub fn name(&self) -> &database::types::nix_cache::NixCacheName {
        &self.name
    }

    pub async fn ensure_cache(
        self,
        pool: &database::Pool,
        cipher: &(impl seal::Seal + seal::Open),
    ) -> Result<database::queries::nix_cache::NixCacheRow, Error> {
        let cache = ensure_cache_with_key(pool, cipher, &self.name, &self.key).await?;
        assert_eq!(cache.name, self.name);
        if self.key.verifying_key().as_bytes() != cache.signing_public_key.as_bytes() {
            return Err(Error::CorruptSigningKey("configured key differs from stored public key"));
        }
        unseal_signing_key(cipher, &cache.signing_key_ciphertext, &cache.signing_public_key)?;
        Ok(cache)
    }
}

async fn ensure_cache_with_key(
    pool: &database::Pool,
    cipher: &impl seal::Seal,
    name: &database::types::nix_cache::NixCacheName,
    signing_key: &ed25519_dalek::SigningKey,
) -> Result<database::queries::nix_cache::NixCacheRow, Error> {
    let public_key = database::types::nix_cache::Ed25519PublicKey::from_bytes(
        signing_key.verifying_key().to_bytes(),
    );
    let ciphertext: seal::Ciphertext<seal::Sensitive> =
        cipher.seal(signing_key.as_bytes().as_slice()).map_err(Error::Seal)?;
    let sealed = database::types::SealedBytea::from(&ciphertext);
    let priority = database::types::PositiveInteger::try_from(
        database::types::nix_cache::NIX_CACHE_PRIORITY_DEFAULT,
    )
    .unwrap_or_else(|_| unreachable!("default cache priority is positive"));
    let cache_name = name.clone();
    pool.write(async move |connection| {
        database::queries::nix_cache::get_or_create_cache(
            connection,
            &cache_name,
            &sealed,
            public_key,
            priority,
        )
        .await
    })
    .await
    .map_err(Error::Database)
}

pub async fn get_public_key(
    pool: &database::Pool,
    name: &database::types::nix_cache::NixCacheName,
) -> Result<PublicKeyOutcome, database::Error> {
    let cache_name = name.clone();
    let found = pool
        .read(async move |connection| {
            database::queries::nix_cache::find_cache_by_name(connection, &cache_name).await
        })
        .await?;
    Ok(match found {
        Some(cache) => {
            PublicKeyOutcome::Found(format_public_key(&cache.name, &cache.signing_public_key))
        },
        None => PublicKeyOutcome::NotFound,
    })
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpstreamKeysOutcome {
    Found(database::types::nix_cache::NixUpstreamKeys),
    NotFound,
}

pub async fn get_upstream_keys(
    pool: &database::Pool,
    name: &database::types::nix_cache::NixCacheName,
) -> Result<UpstreamKeysOutcome, database::Error> {
    let cache_name = name.clone();
    let found = pool
        .read(async move |connection| {
            database::queries::nix_cache::find_cache_by_name(connection, &cache_name).await
        })
        .await?;
    Ok(found.map_or(UpstreamKeysOutcome::NotFound, |cache| {
        UpstreamKeysOutcome::Found(cache.upstream_keys().into_owned())
    }))
}

pub async fn set_upstream_keys(
    pool: &database::Pool,
    name: &database::types::nix_cache::NixCacheName,
    keys: database::types::nix_cache::NixUpstreamKeys,
) -> Result<UpstreamKeysOutcome, database::Error> {
    assert!(keys.as_slice().iter().all(|key| key.name() != name.as_str()));
    let cache_name = name.clone();
    pool.write(async move |connection| {
        let found =
            database::queries::nix_cache::set_upstream_keys(connection, &cache_name, &keys).await?;
        Ok(if found {
            UpstreamKeysOutcome::Found(keys.clone())
        } else {
            UpstreamKeysOutcome::NotFound
        })
    })
    .await
}

fn is_signed_upstream(record: &database::queries::nix_cache::NarinfoRecord) -> bool {
    let fingerprint = narinfo_fingerprint(
        &record.narinfo.store_path,
        &record.nar.nar_sha256,
        record.nar.nar_size,
        &record.narinfo.references_basenames,
    );
    record.cache.upstream_keys().as_slice().iter().any(|key| {
        record.narinfo.signatures.as_slice().iter().any(|signature| {
            verify_nix_signature(key.as_str(), &fingerprint, signature.as_str()).is_ok()
        })
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpstreamPage {
    pub marked: usize,
    pub next: Option<database::types::NixCacheNarinfoId>,
}

async fn signed_upstream(
    records: Vec<database::queries::nix_cache::NarinfoRecord>,
) -> Vec<database::queries::nix_cache::NarinfoRecord> {
    let verified = tokio::task::spawn_blocking(move || {
        records.into_iter().filter(is_signed_upstream).collect()
    });
    verified.await.unwrap_or_else(|error| std::panic::resume_unwind(error.into_panic()))
}

pub async fn mark_upstream_page(
    pool: &database::Pool,
    after: Option<database::types::NixCacheNarinfoId>,
) -> Result<UpstreamPage, database::Error> {
    let page = pool
        .read(async move |connection| {
            database::queries::nix_cache::unmarked_signed_narinfos(connection, after).await
        })
        .await?;
    let next = page.more_after().map(|record| record.narinfo.id);
    let signed = signed_upstream(page.into_rows()).await;
    if signed.is_empty() {
        return Ok(UpstreamPage { marked: 0, next });
    }
    let marked = pool
        .write(async move |connection| {
            database::queries::nix_cache::mark_upstream(connection, &signed).await
        })
        .await?;
    Ok(UpstreamPage { marked, next })
}

pub async fn get_cache_info(
    pool: &database::Pool,
    name: &database::types::nix_cache::NixCacheName,
) -> Result<CacheInfoOutcome, Error> {
    let cache_name = name.clone();
    let found = pool
        .read(async move |connection| {
            database::queries::nix_cache::find_cache_by_name(connection, &cache_name).await
        })
        .await?;
    match found {
        Some(cache) => Ok(CacheInfoOutcome::Found(render_cache_info(cache.priority)?)),
        None => Ok(CacheInfoOutcome::NotFound),
    }
}

pub async fn get_signed_narinfo(
    pool: &database::Pool,
    cipher: &impl seal::Open,
    cache_name: &database::types::nix_cache::NixCacheName,
    store_hash: &database::types::nix_cache::NixStoreHash,
) -> Result<NarinfoOutcome, Error> {
    let query_cache = cache_name.clone();
    let query_hash = store_hash.clone();
    let found = pool
        .read(async move |connection| {
            database::queries::nix_cache::find_narinfo(connection, &query_cache, &query_hash).await
        })
        .await?;
    let Some(record) = found else {
        return Ok(NarinfoOutcome::NotFound);
    };
    let signing_key = unseal_signing_key(
        cipher,
        &record.cache.signing_key_ciphertext,
        &record.cache.signing_public_key,
    )?;
    let body = render_signed_narinfo(&record, &signing_key)?;
    Ok(NarinfoOutcome::Found(body))
}

pub async fn open_cached_nar(
    pool: &database::Pool,
    reader: &dyn NarReader,
    cache_name: &database::types::nix_cache::NixCacheName,
    nar_sha256: &database::types::Sha256Digest,
    mode: NarReadMode,
) -> Result<NarDownloadOutcome, Error> {
    let query_cache = cache_name.clone();
    let query_hash = *nar_sha256;
    let guard = reader.read_guard().await?;
    let found = pool
        .write(async move |connection| {
            let found = database::queries::nix_cache::find_nar_in_cache(
                connection,
                &query_cache,
                &query_hash,
            )
            .await?;
            if mode == NarReadMode::Get
                && let Some(nar) = &found
            {
                database::queries::nix_cache::touch_nar(connection, nar.id).await?;
            }
            Ok(found)
        })
        .await?;
    open_found_nar(reader, guard, found, mode).await
}

pub(crate) async fn open_found_nar(
    reader: &dyn NarReader,
    guard: StoreGuard,
    found: Option<database::queries::nix_cache::NixCacheNarRow>,
    mode: NarReadMode,
) -> Result<NarDownloadOutcome, Error> {
    let Some(nar) = found else {
        return Ok(NarDownloadOutcome::NotFound);
    };
    let expected_size = u64::try_from(*nar.file_size)
        .unwrap_or_else(|_| unreachable!("PositiveBigint is strictly positive"));
    if expected_size > CACHE_NAR_BYTES_MAX {
        return Err(Error::Store(NarStoreError::TooLarge {
            size_bytes: expected_size,
            max_bytes: CACHE_NAR_BYTES_MAX,
        }));
    }
    let opened = reader.open_nar(&nar.nar_sha256, expected_size, CACHE_NAR_BYTES_MAX, mode).await?;
    drop(guard);
    match opened {
        OpenNarOutcome::Opened(opened) => Ok(NarDownloadOutcome::Found(opened)),
        OpenNarOutcome::NotFound => Err(Error::Store(NarStoreError::Missing {
            nar_sha256: database::types::nix_cache::encode_hex_sha256(&nar.nar_sha256),
        })),
    }
}

pub async fn check_store_hash_present(
    pool: &database::Pool,
    cache_id: database::types::NixCacheId,
    store_hash: &database::types::nix_cache::NixStoreHash,
) -> Result<StorePathPresenceOutcome, database::Error> {
    let hash = store_hash.clone();
    let present = pool
        .read(async move |connection| {
            database::queries::nix_cache::has_store_hash(connection, cache_id, &hash).await
        })
        .await?;
    Ok(if present { StorePathPresenceOutcome::Present } else { StorePathPresenceOutcome::Missing })
}

pub async fn find_existing_nar(
    pool: &database::Pool,
    nar_sha256: &database::types::Sha256Digest,
) -> Result<ExistingNarOutcome, database::Error> {
    let hash = *nar_sha256;
    let found = pool
        .read(async move |connection| {
            database::queries::nix_cache::find_nar_by_hash(connection, &hash).await
        })
        .await?;
    Ok(match found {
        Some(nar) => ExistingNarOutcome::Found(nar),
        None => ExistingNarOutcome::Missing,
    })
}

pub async fn record_narinfo(
    pool: &database::Pool,
    input: database::queries::nix_cache::RecordNarinfoInput,
) -> Result<RecordNarinfoOutcome, database::Error> {
    let outcome = pool
        .write(async move |connection| {
            database::queries::nix_cache::record_narinfo(connection, &input).await
        })
        .await?;
    Ok(outcome.into())
}

fn verify_job_cache_access(
    context: &database::queries::ci_runs::JobCheckContext,
    worker_id: database::types::WorkerId,
    lease_id: database::types::LeaseId,
    now: time::OffsetDateTime,
    cache_name: &database::types::nix_cache::NixCacheName,
) -> Result<(), &'static str> {
    let database::queries::ci_runs::JobLifecycle::Running {
        worker_id: owner,
        lease_id: current,
        lease_expires_at,
        ..
    } = context.job.lifecycle
    else {
        return Err("cache uploads require a running job");
    };
    if owner != worker_id || lease_id != current || lease_expires_at <= now {
        return Err("stale cache upload lease");
    }
    if context.job.kind.is_batch() {
        return Err("batch jobs cannot publish cache entries");
    }
    if context.job.is_deploy() {
        return Err("steps with secrets cannot publish cache entries");
    }
    let Some(allowed_cache) = cache_push_target(&context.project, &context.run) else {
        return Err("cache uploads are not enabled or run is not trusted for this project");
    };
    if allowed_cache != cache_name {
        return Err("requested cache does not match the project's configured cache");
    }
    Ok(())
}

const FLAKE_INPUT_CA_PREFIX: &str = "fixed:r:sha256:";

#[must_use]
pub enum FlakeInputOutcome {
    Found {
        nar_size: u64,
        file_size: u64,
        chunks: tokio::sync::mpsc::Receiver<Result<Vec<u8>, std::io::Error>>,
        guard: StoreGuard,
    },
    NotFound,
    StaleLease,
    NotADeploy,
}

enum FlakeInputLookup {
    Found(database::queries::nix_cache::NixCacheNarRow),
    NotFound,
    StaleLease,
    NotADeploy,
}

fn is_flake_input(
    narinfo: &database::queries::nix_cache::NixCacheNarinfoRow,
    store_path: &database::types::nix_cache::NixStorePath,
) -> bool {
    narinfo.store_path == *store_path
        && narinfo.references_basenames.as_slice().is_empty()
        && narinfo.ca.as_ref().is_some_and(|ca| ca.as_str().starts_with(FLAKE_INPUT_CA_PREFIX))
}

pub async fn open_flake_input_for_deploy(
    pool: &database::Pool,
    reader: &dyn NarReader,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    store_path: database::types::nix_cache::NixStorePath,
) -> Result<FlakeInputOutcome, Error> {
    let store_guard = reader.read_guard().await?;
    let lookup = pool
        .write(async move |connection| {
            let Some(context) =
                database::queries::ci_runs::get_job_check_context(connection, job_id).await?
            else {
                return Ok(FlakeInputLookup::StaleLease);
            };
            let database::queries::ci_runs::JobLifecycle::Running {
                worker_id: owner,
                lease_id: current,
                lease_expires_at,
                ..
            } = context.job.lifecycle
            else {
                return Ok(FlakeInputLookup::StaleLease);
            };
            if owner != worker_id
                || lease_id != current
                || lease_expires_at <= connection.now().get()
            {
                return Ok(FlakeInputLookup::StaleLease);
            }
            if !context.job.is_deploy() {
                return Ok(FlakeInputLookup::NotADeploy);
            }
            let Some(cache_name) = &context.project.cache_name else {
                return Ok(FlakeInputLookup::NotFound);
            };
            let record = database::queries::nix_cache::find_narinfo(
                connection,
                cache_name,
                &store_path.store_hash(),
            )
            .await?;
            let Some(record) = record.filter(|found| is_flake_input(&found.narinfo, &store_path))
            else {
                return Ok(FlakeInputLookup::NotFound);
            };
            database::queries::nix_cache::touch_nar(connection, record.nar.id).await?;
            Ok(FlakeInputLookup::Found(record.nar))
        })
        .await?;
    let nar = match lookup {
        FlakeInputLookup::Found(nar) => nar,
        FlakeInputLookup::NotFound => return Ok(FlakeInputOutcome::NotFound),
        FlakeInputLookup::StaleLease => return Ok(FlakeInputOutcome::StaleLease),
        FlakeInputLookup::NotADeploy => return Ok(FlakeInputOutcome::NotADeploy),
    };
    let nar_size = u64::try_from(*nar.nar_size)
        .unwrap_or_else(|_| unreachable!("PositiveBigint is strictly positive"));
    match open_found_nar(reader, store_guard, Some(nar), NarReadMode::Get).await? {
        NarDownloadOutcome::Found(OpenedNar {
            size_bytes,
            body: NarBody::Stream { chunks, guard },
        }) => Ok(FlakeInputOutcome::Found { nar_size, file_size: size_bytes, chunks, guard }),
        NarDownloadOutcome::Found(OpenedNar { body: NarBody::Empty, .. })
        | NarDownloadOutcome::NotFound => Ok(FlakeInputOutcome::NotFound),
    }
}

pub async fn query_missing_paths_for_job(
    pool: &database::Pool,
    limiter: &std::sync::Arc<RunUploadLimiter>,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    cache_name: &database::types::nix_cache::NixCacheName,
    store_paths: Vec<database::types::nix_cache::NixStorePath>,
) -> Result<QueryMissingPathsOutcome, database::Error> {
    assert!(store_paths.len() <= QUERY_MISSING_PATHS_PER_REQUEST_MAX);
    let raw_query_count = u32::try_from(store_paths.len())
        .unwrap_or_else(|_| unreachable!("store_paths bounded by 1024 fits in u32"));
    let mut unique_paths = Vec::with_capacity(store_paths.len());
    let mut seen_hashes = std::collections::BTreeSet::new();
    for path in store_paths {
        let hash = path.store_hash();
        if seen_hashes.insert(hash) {
            unique_paths.push(path);
        }
    }
    let cache_name = cache_name.clone();
    let limiter = std::sync::Arc::clone(limiter);
    let charge = std::sync::OnceLock::new();
    pool.write(async move |connection| {
        let cache_name = &cache_name;
        let Some(context) = database::queries::nix_cache::lock_job(connection, job_id).await?
        else {
            return Ok(QueryMissingPathsOutcome::JobNotFound);
        };
        if let Err(reason) = verify_job_cache_access(
            &context,
            worker_id,
            lease_id,
            connection.now().get(),
            cache_name,
        ) {
            return Ok(QueryMissingPathsOutcome::NotAllowed(reason));
        }
        if let Err(exceeded) =
            *charge.get_or_init(|| limiter.record_query_paths(context.run.id, raw_query_count))
        {
            return Ok(QueryMissingPathsOutcome::LimitExceeded(exceeded));
        }
        let hashes: Vec<database::types::nix_cache::NixStoreHash> =
            unique_paths.iter().map(database::types::nix_cache::NixStorePath::store_hash).collect();
        let mut present = Vec::new();
        if let Some(cache) =
            database::queries::nix_cache::find_cache_by_name(connection, cache_name).await?
        {
            present = database::queries::nix_cache::find_present_store_hashes(
                connection, cache.id, &hashes,
            )
            .await?;
            database::queries::nix_cache::remember_paths(
                connection, job_id, lease_id, cache.id, &present,
            )
            .await?;
            present.extend(
                database::queries::nix_cache::staged_hashes(
                    connection, job_id, lease_id, cache.id, &hashes,
                )
                .await?,
            );
        }
        let present_set: std::collections::BTreeSet<database::types::nix_cache::NixStoreHash> =
            present.into_iter().collect();
        let missing_store_paths: Vec<database::types::nix_cache::NixStorePath> = unique_paths
            .iter()
            .filter(|path| !present_set.contains(&path.store_hash()))
            .cloned()
            .collect();
        assert!(missing_store_paths.len() <= unique_paths.len());
        Ok(QueryMissingPathsOutcome::Missing { run_id: context.run.id, missing_store_paths })
    })
    .await
}

pub async fn authorize_upload_for_job(
    pool: &database::Pool,
    limiter: &std::sync::Arc<RunUploadLimiter>,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    cache_name: &database::types::nix_cache::NixCacheName,
    store_hash: &database::types::nix_cache::NixStoreHash,
) -> Result<AuthorizeUploadOutcome, database::Error> {
    let cache_name = cache_name.clone();
    let store_hash = store_hash.clone();
    let limiter = std::sync::Arc::clone(limiter);
    let charge = std::sync::OnceLock::new();
    pool.write(async move |connection| {
        let Some(context) = database::queries::nix_cache::lock_job(connection, job_id).await?
        else {
            return Ok(AuthorizeUploadOutcome::JobNotFound);
        };
        if let Err(reason) = verify_job_cache_access(
            &context,
            worker_id,
            lease_id,
            connection.now().get(),
            &cache_name,
        ) {
            return Ok(AuthorizeUploadOutcome::NotAllowed(reason));
        }
        let existing_cache =
            database::queries::nix_cache::find_cache_by_name(connection, &cache_name).await?;
        let Some(cache) = existing_cache else {
            return Ok(AuthorizeUploadOutcome::Authorized {
                run_id: context.run.id,
                cache_id: None,
            });
        };
        let present =
            database::queries::nix_cache::has_store_hash(connection, cache.id, &store_hash).await?;
        let hashes = std::slice::from_ref(&store_hash);
        if present {
            if let Err(exceeded) =
                *charge.get_or_init(|| limiter.record_query_paths(context.run.id, 1))
            {
                return Ok(AuthorizeUploadOutcome::LimitExceeded(exceeded));
            }
            database::queries::nix_cache::remember_paths(
                connection, job_id, lease_id, cache.id, hashes,
            )
            .await?;
            return Ok(AuthorizeUploadOutcome::AlreadyPresent { run_id: context.run.id });
        }
        if !database::queries::nix_cache::staged_hashes(
            connection, job_id, lease_id, cache.id, hashes,
        )
        .await?
        .is_empty()
        {
            return Ok(AuthorizeUploadOutcome::AlreadyPresent { run_id: context.run.id });
        }
        Ok(AuthorizeUploadOutcome::Authorized { run_id: context.run.id, cache_id: Some(cache.id) })
    })
    .await
}

enum CacheTarget {
    Existing(database::types::NixCacheId),
    Create {
        sealed: database::types::SealedBytea<seal::Sensitive>,
        public_key: database::types::nix_cache::Ed25519PublicKey,
        priority: database::types::PositiveInteger,
    },
}

pub async fn record_uploaded_narinfo(
    pool: &database::Pool,
    cipher: &impl seal::Seal,
    input: RecordUploadedNarinfoInput,
) -> Result<RecordUploadedNarinfoOutcome, Error> {
    let cache_target = if let Some(id) = input.existing_cache_id {
        CacheTarget::Existing(id)
    } else {
        let mut seed = zeroize::Zeroizing::new([0_u8; ED25519_SEED_BYTES]);
        getrandom::fill(&mut *seed).map_err(Error::Random)?;
        let signing_key = ed25519_dalek::SigningKey::from_bytes(&seed);
        let public_key = database::types::nix_cache::Ed25519PublicKey::from_bytes(
            signing_key.verifying_key().to_bytes(),
        );
        let ciphertext: seal::Ciphertext<seal::Sensitive> =
            cipher.seal(seed.as_slice()).map_err(Error::Seal)?;
        let sealed = database::types::SealedBytea::from(&ciphertext);
        let priority = database::types::PositiveInteger::try_from(
            database::types::nix_cache::NIX_CACHE_PRIORITY_DEFAULT,
        )
        .unwrap_or_else(|_| unreachable!("default cache priority is positive"));
        CacheTarget::Create { sealed, public_key, priority }
    };

    pool.write(async move |connection| {
        let Some(context) =
            database::queries::nix_cache::lock_job(connection, input.job_id).await?
        else {
            return Ok(RecordUploadedNarinfoOutcome::JobNotFound);
        };
        if let Err(reason) = verify_job_cache_access(
            &context,
            input.worker_id,
            input.lease_id,
            connection.now().get(),
            &input.cache_name,
        ) {
            return Ok(RecordUploadedNarinfoOutcome::NotAllowed(reason));
        }
        let machines = database::queries::nix_cache_machines::list(connection).await?;
        let machine = crate::nix_cache_machines::builder_of(
            &machines,
            &input.store_path,
            &input.nar_sha256,
            input.nar_size,
            &input.references_basenames,
            &input.signatures,
        );
        if machine.is_some() {
            return Ok(RecordUploadedNarinfoOutcome::NotAllowed(
                "a registered machine built this path, so a job cannot publish it as its own",
            ));
        }
        let cache_id = match &cache_target {
            CacheTarget::Existing(id) => *id,
            CacheTarget::Create { sealed, public_key, priority } => {
                database::queries::nix_cache::get_or_create_cache(
                    connection,
                    &input.cache_name,
                    sealed,
                    *public_key,
                    *priority,
                )
                .await?
                .id
            },
        };
        let record_input = database::queries::nix_cache::RecordNarinfoInput {
            cache_id,
            store_path: input.store_path.clone(),
            nar_sha256: input.nar_sha256,
            nar_size: input.nar_size,
            file_sha256: input.file_sha256,
            file_size: input.file_size,
            compression: input.compression,
            deriver: input.deriver.clone(),
            references_basenames: input.references_basenames.clone(),
            signatures: input.signatures.clone(),
            ca: input.ca.clone(),
        };
        let outcome = database::queries::nix_cache::stage_upload(
            connection,
            &record_input,
            input.job_id,
            input.lease_id,
        )
        .await?;
        Ok(match outcome {
            database::queries::nix_cache::RecordNarinfoOutcome::Inserted => {
                RecordUploadedNarinfoOutcome::Inserted
            },
            database::queries::nix_cache::RecordNarinfoOutcome::AlreadyPresent => {
                RecordUploadedNarinfoOutcome::AlreadyPresent
            },
            database::queries::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch => {
                RecordUploadedNarinfoOutcome::NarMetadataMismatch
            },
        })
    })
    .await
    .map_err(Error::Database)
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;

    #[test]
    fn signing_matches_real_nix_golden_vectors() {
        let secret_b64 = concat!(
            "rt3ZzTYR67EyqkBvIwkVJvFWCGOUUHbd+G41uJNFbB+",
            "OxjGuOll0Kax8sVOtsqOub8IFQM+qOfTTthelpEpGGA==",
        );
        let expected_public = "test-cache:jsYxrjpZdCmsfLFTrbKjrm/CBUDPqjn007YXpaRKRhg=";
        let expected_sig = concat!(
            "test-cache:9wWi61eWO2gIKXwA91i1XB3naxdt6ZjpDZBXeaVQ90Cy",
            "CayKfJJz1V0UYFf5UJDXO6xk91E9JFK3Uu5wKOm9BA==",
        );

        let raw_secret = base64::engine::general_purpose::STANDARD.decode(secret_b64).unwrap();
        assert_eq!(raw_secret.len(), 64);
        let seed: [u8; 32] = raw_secret[..32].try_into().unwrap();
        let signing_key = ed25519_dalek::SigningKey::from_bytes(&seed);
        let cache_name = database::types::nix_cache::NixCacheName::parse("test-cache").unwrap();
        let pub_key = database::types::nix_cache::Ed25519PublicKey::from_bytes(
            signing_key.verifying_key().to_bytes(),
        );
        assert_eq!(crate::nix_cache::format_public_key(&cache_name, &pub_key), expected_public);

        let store_path = database::types::nix_cache::NixStorePath::parse(
            "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key",
        )
        .unwrap();
        let nar_hash = crate::nix_cache::parse_nix_sha256(
            "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
        )
        .unwrap();
        assert_eq!(
            database::types::nix_cache::encode_nixbase32_sha256(&nar_hash),
            "108fp22ypinlyjzm1mf14mv5ks2h82qbwr2aqnz0v6dbqh14bcfl"
        );
        let fingerprint = crate::nix_cache::narinfo_fingerprint(
            &store_path,
            &nar_hash,
            database::types::PositiveBigint::try_from(168).unwrap(),
            &database::types::nix_cache::NixReferences::empty(),
        );
        assert_eq!(
            fingerprint,
            "1;/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key;\
             sha256:108fp22ypinlyjzm1mf14mv5ks2h82qbwr2aqnz0v6dbqh14bcfl;168;"
        );
        let signature = crate::nix_cache::sign_fingerprint(&cache_name, &signing_key, &fingerprint);
        assert_eq!(signature, expected_sig);
        assert_eq!(
            crate::nix_cache::verify_nix_signature(expected_public, &fingerprint, &signature),
            Ok(())
        );
        let tampered_fingerprint = fingerprint.replace(";168;", ";169;");
        assert!(
            crate::nix_cache::verify_nix_signature(
                expected_public,
                &tampered_fingerprint,
                &signature,
            )
            .is_err()
        );
        let empty_name_pub = expected_public.strip_prefix("test-cache").unwrap();
        let empty_name_sig = signature.strip_prefix("test-cache").unwrap();
        assert!(
            crate::nix_cache::verify_nix_signature(empty_name_pub, &fingerprint, empty_name_sig)
                .is_err()
        );
    }

    #[test]
    fn parses_sri_nixbase32_and_hex_sha256_formats() {
        let sri = crate::nix_cache::parse_nix_sha256(
            "sha256-2YjOZTu1MluoemW2sMy0G66cRByuESq6cFhoBwUjHUY=",
        )
        .unwrap();
        let hex = crate::nix_cache::parse_nix_sha256(
            "sha256:d988ce653bb5325ba87a65b6b0ccb41bae9c441cae112aba7058680705231d46",
        )
        .unwrap();
        let nix32 = crate::nix_cache::parse_nix_sha256(
            "sha256:0ihx4c2hfs2qf2x2l4df3i29rbhvnk6b1dk5gal5ncmm7djwx26r",
        )
        .unwrap();
        assert_eq!(sri, hex);
        assert_eq!(hex, nix32);
        assert!(crate::nix_cache::parse_nix_sha256("md5:abc").is_err());
        assert!(crate::nix_cache::parse_nix_sha256("sha256:short").is_err());
    }

    fn test_project(
        default_branch: &str,
        trust_policy: database::types::ci::TrustPolicy,
        cache_name: Option<&str>,
    ) -> database::queries::ci_projects::Project {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        database::queries::ci_projects::Project {
            cache_push_branches: database::types::ci::CachePushBranches::default(),
            id: database::types::ProjectId::try_from(1).unwrap(),
            slug: database::types::ProjectSlug::try_from("garimpo").unwrap(),
            github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
            github_repo: database::types::GithubRepoName::try_from("garimpo").unwrap(),
            github_repo_id: Some(database::types::PositiveBigint::try_from(100).unwrap()),
            installation_id: Some(database::types::PositiveBigint::try_from(200).unwrap()),
            default_branch: database::types::NonEmptyText::try_from(default_branch.to_owned())
                .unwrap(),
            visibility: database::types::ProjectVisibility::Private,
            mode: database::types::ProjectMode::Gate,
            trust_policy,
            default_labels: database::types::ci::Labels::empty(),
            config_override_toml: None,
            cache_name: cache_name
                .map(|name| database::types::nix_cache::NixCacheName::parse(name).unwrap()),
            enabled: true,
            managed_in_git: false,
            hold_bot_pull_requests: false,
            created_at: now,
            updated_at: now,
        }
    }

    fn test_run(
        trigger: database::queries::ci_runs::RecordedRunTrigger,
        ref_name: &str,
        actor: &str,
    ) -> database::queries::ci_runs::RunRecord {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        database::queries::ci_runs::RunRecord {
            github_check_run_id: None,
            id: database::types::RunId::try_from(10).unwrap(),
            public_id: "01950000-0000-7000-8000-000000000010".parse().unwrap(),
            project_id: database::types::ProjectId::try_from(1).unwrap(),
            trigger,
            ref_name: database::types::GitRefName::try_from(ref_name).unwrap(),
            head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
            priority: database::types::ci::RunPriority::High,
            actor: database::types::GithubActor::try_from(actor).unwrap(),
            lifecycle: database::queries::ci_runs::RunLifecycle::Running { started_at: now },
            activity: database::queries::ci_runs::RunActivity::starting_at(now),
            version: database::types::PositiveBigint::try_from(1).unwrap(),
            root_flake_has_x86_64_linux_checks: None,
            concurrency: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn trust_gate_allows_only_configured_branch_pushes() {
        let trusted_authors =
            database::types::ci::TrustedAuthors::parse(vec!["lorenzolfm".to_owned()]).unwrap();
        let strict_policy = database::types::ci::TrustPolicy::TrustedAuthorsOnly {
            authors: trusted_authors.clone(),
            allow_forks: false,
        };
        let fork_policy = database::types::ci::TrustPolicy::TrustedAuthorsOnly {
            authors: trusted_authors,
            allow_forks: true,
        };
        let base_sha = database::types::Commit::try_from("b".repeat(40)).unwrap();
        let pr_trigger = database::queries::ci_runs::RecordedRunTrigger::PullRequest {
            sender: database::queries::ci_runs::RecordedPullRequestSender::Unknown {
                prior_human_push: false,
            },
            pr_number: database::types::PositiveInteger::try_from(42).unwrap(),
            base_sha,
        };

        let project = test_project("main", strict_policy.clone(), Some("main"));
        let push_main = test_run(
            database::queries::ci_runs::RecordedRunTrigger::Push { base_sha: None },
            "refs/heads/main",
            "anyone",
        );
        assert!(crate::nix_cache::is_trusted_for_cache_push(&project, &push_main));
        assert_eq!(
            crate::nix_cache::cache_push_target(&project, &push_main)
                .map(database::types::nix_cache::NixCacheName::as_str),
            Some("main")
        );

        let mut disabled_project = test_project("main", strict_policy.clone(), Some("main"));
        disabled_project.enabled = false;
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&disabled_project, &push_main));
        assert_eq!(crate::nix_cache::cache_push_target(&disabled_project, &push_main), None);

        let no_cache_project = test_project("main", strict_policy.clone(), None);
        assert_eq!(crate::nix_cache::cache_push_target(&no_cache_project, &push_main), None);

        let push_feature = test_run(
            database::queries::ci_runs::RecordedRunTrigger::Push { base_sha: None },
            "refs/heads/feature",
            "lorenzolfm",
        );
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&project, &push_feature));
        let mut configured = project.clone();
        configured.cache_push_branches =
            database::types::ci::CachePushBranches::parse(vec!["feature".to_owned()]).unwrap();
        assert!(crate::nix_cache::is_trusted_for_cache_push(&configured, &push_feature));

        let push_tag = test_run(
            database::queries::ci_runs::RecordedRunTrigger::Push { base_sha: None },
            "refs/tags/v1.0.0",
            "lorenzolfm",
        );
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&project, &push_tag));

        let custom_branch_project = test_project("trunk", strict_policy, Some("main"));
        let push_trunk = test_run(
            database::queries::ci_runs::RecordedRunTrigger::Push { base_sha: None },
            "refs/heads/trunk",
            "lorenzolfm",
        );
        assert!(crate::nix_cache::is_trusted_for_cache_push(&custom_branch_project, &push_trunk));
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&custom_branch_project, &push_main));

        let trusted_pr = test_run(pr_trigger.clone(), "refs/pull/42/head", "LorenzoLFM");
        assert_eq!(crate::nix_cache::cache_push_target(&project, &trusted_pr), None);
        let pr_on_main = test_run(pr_trigger.clone(), "refs/heads/main", "lorenzolfm");
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&project, &pr_on_main));

        let untrusted_pr = test_run(pr_trigger, "refs/pull/42/head", "outsider");
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&project, &untrusted_pr));

        let fork_project = test_project("main", fork_policy, Some("main"));
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&fork_project, &trusted_pr));

        let any_author_project =
            test_project("main", database::types::ci::TrustPolicy::AnyAuthor, Some("main"));
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&any_author_project, &trusted_pr));

        let manual = test_run(
            database::queries::ci_runs::RecordedRunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::empty(),
            },
            "refs/heads/main",
            "lorenzolfm",
        );
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&project, &manual));

        let schedule = test_run(
            database::queries::ci_runs::RecordedRunTrigger::Schedule { base_sha: None },
            "refs/heads/main",
            "lorenzolfm",
        );
        assert!(!crate::nix_cache::is_trusted_for_cache_push(&project, &schedule));
    }

    #[test]
    fn run_upload_limiter_enforces_caps_releases_uncommitted_and_bounds_capacity() {
        let limiter = std::sync::Arc::new(crate::nix_cache::RunUploadLimiter::with_limits(
            crate::nix_cache::RunUploadLimits {
                max_queried_paths: 5,
                max_uploaded_paths: 2,
                max_uploaded_bytes: 100,
            },
            2,
        ));
        let run1 = database::types::RunId::try_from(1).unwrap();
        let run2 = database::types::RunId::try_from(2).unwrap();
        let run3 = database::types::RunId::try_from(3).unwrap();

        assert_eq!(limiter.record_query_paths(run1, 3), Ok(()));
        assert_eq!(limiter.record_query_paths(run1, 2), Ok(()));
        assert_eq!(
            limiter.record_query_paths(run1, 1),
            Err(crate::nix_cache::RunUploadLimitExceeded::QueriedPaths { attempted: 6, max: 5 })
        );

        let uncommitted = limiter.reserve_upload(run1, 80).unwrap();
        assert_eq!(
            limiter.reserve_upload(run1, 30).unwrap_err(),
            crate::nix_cache::RunUploadLimitExceeded::UploadedBytes { attempted: 110, max: 100 }
        );
        drop(uncommitted);

        let first = limiter.reserve_upload(run1, 60).unwrap();
        first.commit();
        let second = limiter.reserve_upload(run1, 40).unwrap();
        second.commit();
        assert_eq!(
            limiter.reserve_upload(run1, 1).unwrap_err(),
            crate::nix_cache::RunUploadLimitExceeded::UploadedPaths { attempted: 3, max: 2 }
        );

        assert_eq!(limiter.record_query_paths(run2, 5), Ok(()));
        assert_eq!(limiter.record_query_paths(run3, 5), Ok(()));
        assert_eq!(limiter.record_query_paths(run1, 1), Ok(()));

        let stale_reservation = limiter.reserve_upload(run1, 80).unwrap();
        assert_eq!(limiter.record_query_paths(run2, 1), Ok(()));
        assert_eq!(limiter.record_query_paths(run3, 1), Ok(()));
        let fresh_reservation = limiter.reserve_upload(run1, 60).unwrap();
        drop(stale_reservation);
        assert_eq!(
            limiter.reserve_upload(run1, 50).unwrap_err(),
            crate::nix_cache::RunUploadLimitExceeded::UploadedBytes { attempted: 110, max: 100 }
        );
        drop(fresh_reservation);
        assert!(limiter.reserve_upload(run1, 100).is_ok());
    }
}
