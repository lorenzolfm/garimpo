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

const _: () = assert!(CACHE_INFO_BYTES_MAX > 0);
const _: () = assert!(CACHE_NARINFO_BYTES_MAX > CACHE_INFO_BYTES_MAX);
const _: () = assert!(CACHE_NAR_BYTES_MAX <= CACHE_NAR_UNCOMPRESSED_BYTES_MAX);
const _: () = assert!(CACHE_NAR_CHUNK_BYTES > 0);
const _: () = assert!(!CACHE_HANDLER_TIMEOUT.is_zero());
const _: () = assert!(!CACHE_NAR_READ_TIMEOUT.is_zero());
const _: () = assert!(CACHE_NAR_TRANSFER_TIMEOUT.as_secs() >= CACHE_NAR_READ_TIMEOUT.as_secs());
const _: () = assert!(ED25519_SEED_BYTES == 32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NarReadMode {
    Get,
    Head,
}

pub enum NarBody {
    Empty,
    Stream(tokio::sync::mpsc::Receiver<Result<Vec<u8>, std::io::Error>>),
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

pub trait NarReader: Send + Sync + 'static {
    fn open_nar<'a>(
        &'a self,
        nar_sha256: &'a database::types::Sha256Digest,
        expected_size_bytes: u64,
        max_size_bytes: u64,
        mode: NarReadMode,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<OpenNarOutcome, NarStoreError>> + Send + 'a>>;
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

fn render_cache_info(priority: database::types::PositiveInteger) -> Result<String, Error> {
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

fn render_signed_narinfo(
    record: &database::queries::nix_cache::NarinfoRecord,
    signing_key: &ed25519_dalek::SigningKey,
) -> Result<String, Error> {
    let nar_hash_b32 = database::types::nix_cache::encode_nixbase32_sha256(&record.nar.nar_sha256);
    let file_hash_b32 =
        database::types::nix_cache::encode_nixbase32_sha256(&record.nar.file_sha256);
    let nar_size = record.nar.nar_size;
    let file_size = *record.nar.file_size;
    let fingerprint = narinfo_fingerprint(
        &record.narinfo.store_path,
        &record.nar.nar_sha256,
        nar_size,
        &record.narinfo.references_basenames,
    );
    let cache_signature = sign_fingerprint(&record.cache.name, signing_key, &fingerprint);

    let mut rendered = String::with_capacity(512);
    fmt_infallible(writeln!(rendered, "StorePath: {}", record.narinfo.store_path));
    fmt_infallible(writeln!(
        rendered,
        "URL: nar/{nar_hash_b32}.{}",
        record.nar.compression.file_extension()
    ));
    fmt_infallible(writeln!(rendered, "Compression: {}", record.nar.compression));
    fmt_infallible(writeln!(rendered, "FileHash: sha256:{file_hash_b32}"));
    fmt_infallible(writeln!(rendered, "FileSize: {file_size}"));
    fmt_infallible(writeln!(rendered, "NarHash: sha256:{nar_hash_b32}"));
    fmt_infallible(writeln!(rendered, "NarSize: {}", *nar_size));
    rendered.push_str("References:");
    let refs = record.narinfo.references_basenames.as_slice();
    if refs.is_empty() {
        rendered.push_str(" \n");
    } else {
        for reference in refs {
            rendered.push(' ');
            rendered.push_str(reference.as_str());
        }
        rendered.push('\n');
    }
    if let Some(deriver) = &record.narinfo.deriver {
        fmt_infallible(writeln!(rendered, "Deriver: {deriver}"));
    }
    fmt_infallible(writeln!(rendered, "Sig: {cache_signature}"));
    for stored_sig in record.narinfo.signatures.as_slice() {
        if stored_sig.as_str() != cache_signature {
            fmt_infallible(writeln!(rendered, "Sig: {stored_sig}"));
        }
    }
    if let Some(ca) = &record.narinfo.ca {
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

pub async fn ensure_cache(
    pool: &database::Pool,
    cipher: &impl seal::Seal,
    name: &database::types::nix_cache::NixCacheName,
) -> Result<database::queries::nix_cache::NixCacheRow, Error> {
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
    let found = pool
        .read(async move |connection| {
            database::queries::nix_cache::find_nar_in_cache(connection, &query_cache, &query_hash)
                .await
        })
        .await?;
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
    match reader.open_nar(&nar.nar_sha256, expected_size, CACHE_NAR_BYTES_MAX, mode).await? {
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
    Ok(match outcome {
        database::queries::nix_cache::RecordNarinfoOutcome::Inserted => {
            RecordNarinfoOutcome::Inserted
        },
        database::queries::nix_cache::RecordNarinfoOutcome::AlreadyPresent => {
            RecordNarinfoOutcome::AlreadyPresent
        },
        database::queries::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch => {
            RecordNarinfoOutcome::NarMetadataMismatch
        },
    })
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
}
