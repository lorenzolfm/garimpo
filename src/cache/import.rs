use sha2::Digest as _;
use std::io::Read as _;
use std::io::Write as _;

pub const IMPORT_INPUT_PATHS_MAX: usize = 256;
const IMPORT_CONCURRENCY_MAX: usize = 4;
const STDERR_BYTES_MAX: usize = 64 * 1024;
const ZSTD_COMPRESSION_LEVEL: i32 = 3;
const DUMP_BUFFER_BYTES: usize = 64 * 1024;
const EINTR_RETRIES_MAX: u32 = 16;

const _: () = assert!(IMPORT_CONCURRENCY_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalPathInfo {
    pub store_path: database::types::nix_cache::NixStorePath,
    pub nar_sha256: database::types::Sha256Digest,
    pub nar_size: database::types::PositiveBigint,
    pub references: database::types::nix_cache::NixReferences,
    pub deriver: Option<database::types::nix_cache::NixDeriverName>,
    pub signatures: database::types::nix_cache::NixSignatures,
    pub ca: Option<database::types::nix_cache::NixCa>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    pub cache_name: database::types::nix_cache::NixCacheName,
    pub public_key: String,
    pub imported: usize,
    pub skipped: usize,
}

fn convert_parsed_path_info(
    parsed: nix_cache_core::ParsedPathInfo,
) -> Result<LocalPathInfo, String> {
    let store_path = database::types::nix_cache::NixStorePath::parse(parsed.store_path)
        .map_err(|error| format!("invalid store path: {error}"))?;
    let nar_sha256 = database::types::Sha256Digest::from(parsed.nar_sha256);
    let nar_size_i64 = i64::try_from(parsed.nar_size)
        .map_err(|_| format!("{store_path}: narSize overflows i64"))?;
    let nar_size = database::types::PositiveBigint::try_from(nar_size_i64)
        .map_err(|_| format!("{store_path}: narSize must be positive"))?;
    let references = database::types::nix_cache::NixReferences::parse_and_sort(parsed.references)
        .map_err(|error| format!("{store_path}: invalid references: {error}"))?;
    let deriver = match parsed.deriver {
        None => None,
        Some(value) => Some(
            database::types::nix_cache::NixDeriverName::parse(&value)
                .map_err(|error| format!("{store_path}: invalid deriver {value:?}: {error}"))?,
        ),
    };
    let signatures = database::types::nix_cache::NixSignatures::parse(parsed.signatures)
        .map_err(|error| format!("{store_path}: invalid signatures: {error}"))?;
    let ca = match parsed.ca {
        None => None,
        Some(value) => Some(
            database::types::nix_cache::NixCa::parse(value)
                .map_err(|error| format!("{store_path}: invalid ca: {error}"))?,
        ),
    };
    Ok(LocalPathInfo { store_path, nar_sha256, nar_size, references, deriver, signatures, ca })
}

pub fn parse_path_info_json(bytes: &[u8]) -> Result<Vec<LocalPathInfo>, String> {
    nix_cache_core::parse_path_info_json(bytes)?.into_iter().map(convert_parsed_path_info).collect()
}

fn read_bounded_bytes(
    mut reader: impl std::io::Read,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), std::io::Error> {
    let mut out = Vec::new();
    let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX).saturating_add(1);
    reader.by_ref().take(limit).read_to_end(&mut out)?;
    let truncated = out.len() > max_bytes;
    if truncated {
        out.truncate(max_bytes);
    }
    Ok((out, truncated))
}

type StderrReaderHandle = std::thread::JoinHandle<Result<(Vec<u8>, bool), std::io::Error>>;

struct SubprocessGuard {
    child: Option<std::process::Child>,
    stderr_thread: Option<StderrReaderHandle>,
}

impl SubprocessGuard {
    fn new(child: std::process::Child, stderr_thread: StderrReaderHandle) -> Self {
        Self { child: Some(child), stderr_thread: Some(stderr_thread) }
    }

    fn wait_and_collect(mut self) -> Result<(std::process::ExitStatus, String), std::io::Error> {
        let mut child =
            self.child.take().unwrap_or_else(|| unreachable!("SubprocessGuard owns child"));
        let status = child.wait()?;
        let stderr_text = self
            .stderr_thread
            .take()
            .and_then(|handle| handle.join().ok())
            .and_then(Result::ok)
            .map_or_default(|(bytes, _)| String::from_utf8_lossy(&bytes).trim().to_owned());
        Ok((status, stderr_text))
    }
}

impl Drop for SubprocessGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.kill());
            drop(child.wait());
        }
        if let Some(handle) = self.stderr_thread.take() {
            drop(handle.join());
        }
    }
}

fn query_local_closure(paths: &[String]) -> Result<Vec<LocalPathInfo>, String> {
    if paths.is_empty() {
        return Err("at least one store path is required".to_owned());
    }
    if paths.len() > IMPORT_INPUT_PATHS_MAX {
        return Err(format!(
            "{} input paths exceeds maximum {IMPORT_INPUT_PATHS_MAX}",
            paths.len()
        ));
    }
    let mut child = std::process::Command::new("nix")
        .args([
            "--extra-experimental-features",
            "nix-command",
            "path-info",
            "--recursive",
            "--json",
            "--",
        ])
        .args(paths)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to run 'nix path-info': {error}"))?;

    let stdout_pipe =
        child.stdout.take().ok_or_else(|| "nix path-info: missing stdout pipe".to_owned())?;
    let stderr_pipe =
        child.stderr.take().ok_or_else(|| "nix path-info: missing stderr pipe".to_owned())?;
    let stderr_thread =
        std::thread::spawn(move || read_bounded_bytes(stderr_pipe, STDERR_BYTES_MAX));
    let guard = SubprocessGuard::new(child, stderr_thread);
    let (stdout_bytes, stdout_truncated) =
        read_bounded_bytes(stdout_pipe, nix_cache_core::PATH_INFO_JSON_BYTES_MAX)
            .map_err(|error| format!("reading nix path-info stdout: {error}"))?;
    if stdout_truncated {
        return Err(format!(
            "nix path-info output exceeded {} bytes",
            nix_cache_core::PATH_INFO_JSON_BYTES_MAX
        ));
    }
    let (status, stderr_text) =
        guard.wait_and_collect().map_err(|error| format!("waiting for nix path-info: {error}"))?;
    if !status.success() {
        return Err(format!("nix path-info exited with {status}: {stderr_text}"));
    }
    parse_path_info_json(&stdout_bytes)
}

fn dump_and_compress_nar(
    store: &crate::cache::store::LocalNarStore,
    info: &LocalPathInfo,
) -> Result<(database::types::Sha256Digest, database::types::PositiveBigint, std::fs::File), String>
{
    let (temp_path, temp_file) = store
        .allocate_temp_file()
        .map_err(|error| format!("{}: creating temporary NAR file: {error}", info.store_path))?;
    let temp = crate::cache::store::TempFileGuard::new(temp_path);
    dump_and_compress_into_file(temp, temp_file, store, info)
}

fn dump_and_compress_into_file(
    temp: crate::cache::store::TempFileGuard,
    temp_file: std::fs::File,
    store: &crate::cache::store::LocalNarStore,
    info: &LocalPathInfo,
) -> Result<(database::types::Sha256Digest, database::types::PositiveBigint, std::fs::File), String>
{
    let mut child = std::process::Command::new("nix")
        .args([
            "--extra-experimental-features",
            "nix-command",
            "store",
            "dump-path",
            "--",
            info.store_path.as_str(),
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| {
            format!("{}: failed to run 'nix store dump-path': {error}", info.store_path)
        })?;

    let mut stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| format!("{}: nix store dump-path missing stdout pipe", info.store_path))?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| format!("{}: nix store dump-path missing stderr pipe", info.store_path))?;
    let stderr_thread =
        std::thread::spawn(move || read_bounded_bytes(stderr_pipe, STDERR_BYTES_MAX));
    let guard = SubprocessGuard::new(child, stderr_thread);

    let writer =
        nix_cache_core::HashingWriter::new(temp_file, features::nix_cache::CACHE_NAR_BYTES_MAX);
    let mut encoder = zstd::stream::write::Encoder::new(writer, ZSTD_COMPRESSION_LEVEL)
        .map_err(|error| format!("{}: initializing zstd encoder: {error}", info.store_path))?;

    let mut nar_hasher = sha2::Sha256::new();
    let mut nar_size: u64 = 0;
    let mut buffer = vec![0_u8; DUMP_BUFFER_BYTES];
    let mut eintr_retries: u32 = 0;
    loop {
        let count = match stdout_pipe.read(&mut buffer) {
            Ok(read) => {
                eintr_retries = 0;
                read
            },
            Err(error)
                if error.kind() == std::io::ErrorKind::Interrupted
                    && eintr_retries < EINTR_RETRIES_MAX =>
            {
                eintr_retries += 1;
                continue;
            },
            Err(error) => {
                return Err(format!("{}: reading nix store dump-path: {error}", info.store_path));
            },
        };
        if count == 0 {
            break;
        }
        let count_u64 = u64::try_from(count).unwrap_or(u64::MAX);
        nar_size = nar_size.saturating_add(count_u64);
        if nar_size > features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX {
            return Err(format!(
                "{}: dumped NAR exceeds maximum uncompressed size {}",
                info.store_path,
                features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX
            ));
        }
        let chunk = &buffer[..count];
        nar_hasher.update(chunk);
        encoder
            .write_all(chunk)
            .map_err(|error| format!("{}: compressing NAR: {error}", info.store_path))?;
    }
    drop(stdout_pipe);

    let hashing_writer = encoder
        .finish()
        .map_err(|error| format!("{}: finalizing zstd stream: {error}", info.store_path))?;
    let (file, file_digest, compressed_bytes) = hashing_writer
        .finish()
        .map_err(|error| format!("{}: flushing compressed NAR: {error}", info.store_path))?;
    file.sync_all()
        .map_err(|error| format!("{}: syncing compressed NAR: {error}", info.store_path))?;
    let file_sha256 = database::types::Sha256Digest::from(file_digest);

    let (status, stderr_text) = guard.wait_and_collect().map_err(|error| {
        format!("{}: waiting for nix store dump-path: {error}", info.store_path)
    })?;
    if !status.success() {
        return Err(format!(
            "{}: nix store dump-path exited with {status}: {stderr_text}",
            info.store_path
        ));
    }

    let computed_nar_digest: [u8; database::types::SHA256_BYTES] = nar_hasher.finalize().into();
    let computed_nar_sha256 = database::types::Sha256Digest::from(computed_nar_digest);
    let expected_nar_size = u64::try_from(*info.nar_size)
        .unwrap_or_else(|_| unreachable!("PositiveBigint is strictly positive"));
    if computed_nar_sha256 != info.nar_sha256 || nar_size != expected_nar_size {
        return Err(format!(
            "{}: dumped NAR hash/size did not match nix path-info metadata",
            info.store_path
        ));
    }
    let file_size_signed = i64::try_from(compressed_bytes)
        .map_err(|_| format!("{}: compressed NAR size overflows i64", info.store_path))?;
    let file_size = database::types::PositiveBigint::try_from(file_size_signed)
        .map_err(|_| format!("{}: compressed NAR is empty", info.store_path))?;

    let verified = crate::cache::store::VerifiedTempNar::lock(temp, file)
        .map_err(|error| format!("{}: locking compressed NAR: {error}", info.store_path))?;
    let (placed, guard) = store
        .place_locked_nar_from_temp(verified, &info.nar_sha256)
        .map_err(|error| format!("{}: storing compressed NAR: {error}", info.store_path))?;
    match placed {
        crate::cache::store::PlacedNar::PlacedNew => Ok((file_sha256, file_size, guard)),
        crate::cache::store::PlacedNar::AlreadyExisted { file_sha256, file_size } => {
            Ok((file_sha256, file_size, guard))
        },
    }
}

struct MissingNar {
    first: LocalPathInfo,
    others: Vec<LocalPathInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportPathOutcome {
    Imported,
    Skipped,
}

enum MetadataSource {
    Prefetched(database::queries::nix_cache::NarInput),
    Verified(database::queries::nix_cache::NarInput),
}

struct LockedNar {
    metadata: MetadataSource,
    guard: std::fs::File,
}

trait ImportBackend: Clone + Send + 'static {
    type Prepared: Send + 'static;

    async fn find_present_store_hashes(
        &self,
        store_hashes: Vec<database::types::nix_cache::NixStoreHash>,
    ) -> Result<Vec<database::types::nix_cache::NixStoreHash>, String>;

    async fn find_nars_by_hashes(
        &self,
        hashes: Vec<database::types::Sha256Digest>,
    ) -> Result<Vec<database::queries::nix_cache::NarInput>, String>;

    fn prepare_nar(
        &self,
        info: &LocalPathInfo,
        existing: Option<database::queries::nix_cache::NarInput>,
    ) -> Result<Self::Prepared, String>;

    async fn record_path(
        &self,
        info: LocalPathInfo,
        nar: &mut Self::Prepared,
    ) -> Result<ImportPathOutcome, String>;
}

#[derive(Clone)]
struct LiveImportBackend {
    pool: database::Pool,
    store: crate::cache::store::LocalNarStore,
    cache_id: database::types::NixCacheId,
    cache_name: database::types::nix_cache::NixCacheName,
}

impl ImportBackend for LiveImportBackend {
    type Prepared = LockedNar;

    async fn find_present_store_hashes(
        &self,
        store_hashes: Vec<database::types::nix_cache::NixStoreHash>,
    ) -> Result<Vec<database::types::nix_cache::NixStoreHash>, String> {
        let cache_id = self.cache_id;
        database::within(
            database::Budget::of(1),
            self.pool.read(async move |connection| {
                database::queries::nix_cache::find_present_store_hashes(
                    connection,
                    cache_id,
                    &store_hashes,
                )
                .await
            }),
        )
        .await
        .map_err(|error| format!("checking cache presence for '{}': {error}", self.cache_name))
    }

    async fn find_nars_by_hashes(
        &self,
        hashes: Vec<database::types::Sha256Digest>,
    ) -> Result<Vec<database::queries::nix_cache::NarInput>, String> {
        database::within(
            database::Budget::of(1),
            self.pool.read(async move |connection| {
                database::queries::nix_cache::find_nars_by_hashes(connection, &hashes).await
            }),
        )
        .await
        .map_err(|error| format!("checking existing NARs for '{}': {error}", self.cache_name))
    }

    fn prepare_nar(
        &self,
        info: &LocalPathInfo,
        existing: Option<database::queries::nix_cache::NarInput>,
    ) -> Result<LockedNar, String> {
        if let Some(metadata) = existing
            && let Some(guard) = self
                .store
                .lock_existing_nar(&info.nar_sha256)
                .map_err(|error| format!("{}: locking NAR file: {error}", info.store_path))?
        {
            assert_eq!(metadata.nar_sha256, info.nar_sha256);
            return Ok(LockedNar { metadata: MetadataSource::Prefetched(metadata), guard });
        }
        let (file_sha256, file_size, guard) = dump_and_compress_nar(&self.store, info)?;
        Ok(LockedNar {
            metadata: MetadataSource::Verified(database::queries::nix_cache::NarInput {
                nar_sha256: info.nar_sha256,
                nar_size: info.nar_size,
                file_sha256,
                file_size,
                compression: database::types::nix_cache::NixNarCompression::Zstd,
            }),
            guard,
        })
    }

    async fn record_path(
        &self,
        info: LocalPathInfo,
        nar: &mut LockedNar,
    ) -> Result<ImportPathOutcome, String> {
        let metadata = match nar.metadata {
            MetadataSource::Prefetched(metadata) | MetadataSource::Verified(metadata) => metadata,
        };
        assert_eq!(metadata.nar_sha256, info.nar_sha256);
        if metadata.nar_size != info.nar_size {
            return import_outcome(
                &info.store_path,
                features::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch,
            );
        }
        let mut input = database::queries::nix_cache::RecordNarinfoInput {
            cache_id: self.cache_id,
            store_path: info.store_path.clone(),
            nar_sha256: metadata.nar_sha256,
            nar_size: metadata.nar_size,
            file_sha256: metadata.file_sha256,
            file_size: metadata.file_size,
            compression: metadata.compression,
            deriver: info.deriver,
            references_basenames: info.references,
            signatures: info.signatures,
            ca: info.ca,
        };
        let record_error = |error| format!("{}: recording narinfo: {error}", info.store_path);
        if let MetadataSource::Prefetched(_) = nar.metadata {
            let recorded = database::within(
                database::Budget::of(1),
                self.pool.write(async |connection| {
                    database::queries::nix_cache::record_existing_narinfo(connection, &input).await
                }),
            )
            .await
            .map_err(record_error)?;
            if let Some(outcome) = recorded {
                return import_outcome(&info.store_path, outcome.into());
            }
            let mut file = nar
                .guard
                .try_clone()
                .map_err(|error| format!("{}: cloning NAR file: {error}", info.store_path))?;
            let (file_sha256, file_size) = tokio::task::spawn_blocking(move || {
                crate::cache::store::hash_nar_file(
                    &mut file,
                    features::nix_cache::CACHE_NAR_BYTES_MAX,
                )
            })
            .await
            .map_err(|error| format!("{}: NAR hash task failed: {error}", info.store_path))?
            .map_err(|error| format!("{}: hashing NAR file: {error}", info.store_path))?;
            nar.metadata = MetadataSource::Verified(database::queries::nix_cache::NarInput {
                file_sha256,
                file_size,
                ..metadata
            });
            input.file_sha256 = file_sha256;
            input.file_size = file_size;
        }
        let outcome = database::within(
            database::Budget::of(1),
            features::nix_cache::record_narinfo(&self.pool, input),
        )
        .await
        .map_err(record_error)?;
        import_outcome(&info.store_path, outcome)
    }
}

fn import_outcome(
    store_path: &database::types::nix_cache::NixStorePath,
    outcome: features::nix_cache::RecordNarinfoOutcome,
) -> Result<ImportPathOutcome, String> {
    match outcome {
        features::nix_cache::RecordNarinfoOutcome::Inserted => Ok(ImportPathOutcome::Imported),
        features::nix_cache::RecordNarinfoOutcome::AlreadyPresent => Ok(ImportPathOutcome::Skipped),
        features::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch => Err(format!(
            "{store_path}: existing NAR record disagrees with compressed file metadata"
        )),
    }
}

async fn run_import_pipeline<B: ImportBackend>(
    backend: B,
    closure: Vec<LocalPathInfo>,
) -> Result<(usize, usize), String> {
    assert!(closure.len() <= nix_cache_core::CLOSURE_PATHS_MAX);
    let batch_max = usize::from(database::queries::nix_cache::QUERY_MISSING_PATHS_MAX);
    let mut present_hashes = std::collections::BTreeSet::new();
    for chunk in closure.chunks(batch_max) {
        let store_hashes: Vec<database::types::nix_cache::NixStoreHash> =
            chunk.iter().map(|info| info.store_path.store_hash()).collect();
        let found = backend.find_present_store_hashes(store_hashes).await?;
        present_hashes.extend(found);
    }

    let path_count = closure.len();
    let mut missing = std::collections::BTreeMap::<_, MissingNar>::new();
    let mut skipped = 0_usize;
    for info in closure {
        if present_hashes.contains(&info.store_path.store_hash()) {
            skipped += 1;
        } else {
            match missing.entry(info.nar_sha256) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(MissingNar { first: info, others: Vec::new() });
                },
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    entry.get_mut().others.push(info);
                },
            }
        }
    }
    assert!(missing.len() <= path_count - skipped);
    if missing.is_empty() {
        assert_eq!(skipped, path_count);
        return Ok((0, skipped));
    }

    let hashes: Vec<_> = missing.keys().copied().collect();
    let mut existing_nars = std::collections::BTreeMap::new();
    for chunk in hashes.chunks(batch_max) {
        let found = backend.find_nars_by_hashes(chunk.to_vec()).await?;
        existing_nars.extend(found.into_iter().map(|nar| (nar.nar_sha256, nar)));
    }
    assert!(existing_nars.len() <= missing.len());

    let mut pending = missing.into_iter();
    let mut tasks = tokio::task::JoinSet::new();
    let mut imported = 0_usize;
    let group_count = pending.len();
    for _ in 0..group_count {
        while tasks.len() < IMPORT_CONCURRENCY_MAX {
            let Some((hash, paths)) = pending.next() else {
                break;
            };
            assert_eq!(paths.first.nar_sha256, hash);
            let existing = existing_nars.remove(&hash);
            let worker = backend.clone();
            tasks.spawn_blocking(move || {
                let nar = worker.prepare_nar(&paths.first, existing)?;
                Ok((paths, nar))
            });
        }
        assert!(!tasks.is_empty());
        assert!(tasks.len() <= IMPORT_CONCURRENCY_MAX);
        let Some(joined) = tasks.join_next().await else {
            unreachable!("one task for each missing NAR")
        };
        let prepared =
            joined.map_err(|error| format!("cache import task failed: {error}")).flatten();
        let (paths, mut nar) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                tasks.shutdown().await;
                return Err(error);
            },
        };
        for info in std::iter::once(paths.first).chain(paths.others) {
            match backend.record_path(info, &mut nar).await {
                Ok(ImportPathOutcome::Imported) => imported += 1,
                Ok(ImportPathOutcome::Skipped) => skipped += 1,
                Err(error) => {
                    tasks.shutdown().await;
                    return Err(error);
                },
            }
        }
    }
    assert!(tasks.is_empty());
    assert_eq!(imported + skipped, path_count);
    Ok((imported, skipped))
}

pub async fn import_closure(
    pool: &database::Pool,
    cipher: &(impl seal::Seal + seal::Open),
    store: &crate::cache::store::LocalNarStore,
    cache_name: &database::types::nix_cache::NixCacheName,
    paths: &[String],
    signing_key_file: Option<&std::path::Path>,
) -> Result<ImportSummary, String> {
    store.ensure_ready()?;
    let key = match signing_key_file {
        Some(path) => Some(
            crate::cache::read_signing_key(path)
                .await
                .map_err(|error| format!("CACHE_SIGNING_KEY_FILE: {error}"))?,
        ),
        None => None,
    };
    let cache = database::within(database::Budget::of(1), async {
        match key {
            Some(key) if key.name() == cache_name => key.ensure_cache(pool, cipher).await,
            _ => features::nix_cache::ensure_cache(pool, cipher, cache_name).await,
        }
    })
    .await
    .map_err(|error| format!("ensuring cache '{cache_name}': {error}"))?;
    let public_key = features::nix_cache::format_public_key(&cache.name, &cache.signing_public_key);

    let owned_paths = paths.to_vec();
    let closure = tokio::task::spawn_blocking(move || query_local_closure(&owned_paths))
        .await
        .map_err(|error| format!("nix path-info task failed: {error}"))??;

    let backend = LiveImportBackend {
        pool: pool.clone(),
        store: store.clone(),
        cache_id: cache.id,
        cache_name: cache.name.clone(),
    };
    let (imported, skipped) = run_import_pipeline(backend, closure).await?;

    Ok(ImportSummary { cache_name: cache.name, public_key, imported, skipped })
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_both_nix_path_info_object_and_array_json_formats() {
        let object_json = r#"{
          "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key": {
            "ca": "fixed:sha256:0fji0xbsfjakywwcnjihgjhq665qbfr3i2rvsjn9cgvva50br23w",
            "deriver": null,
            "narHash": "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
            "narSize": 168,
            "references": [],
            "signatures": []
          }
        }"#;
        let parsed = crate::cache::import::parse_path_info_json(object_json.as_bytes()).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed[0].store_path.as_str(),
            "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key"
        );
        assert_eq!(parsed[0].store_path.store_hash().as_str(), "2al3w435kf5zd3b46yspkwg0vbkabcyb");
        assert_eq!(*parsed[0].nar_size, 168);
        assert_eq!(
            parsed[0].ca.as_ref().map(database::types::nix_cache::NixCa::as_str),
            Some("fixed:sha256:0fji0xbsfjakywwcnjihgjhq665qbfr3i2rvsjn9cgvva50br23w")
        );

        let array_json = concat!(
            r#"[{"path": "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-cache-probe","#,
            r#""deriver": "/nix/store/a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-cache-probe.drv","#,
            r#""narHash": "sha256:1xmr8jicvzszfzpz46g37mlpvbzjl2wpwvl2b05psipssyp1sm8h","#,
            r#""narSize": 120,"#,
            r#""references": ["/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-cache-probe"],"#,
            r#""signatures": ["main:zOXX6cBExsEDez/8KM4mttFz2mShCgjO03rfLSWaWrMlzmVZ"#,
            r#"0H7iJS9A7L4ARJ4y6DOumzFlDR9CD7r6edi7AA=="]}]"#,
        );
        let parsed_array =
            crate::cache::import::parse_path_info_json(array_json.as_bytes()).unwrap();
        assert_eq!(parsed_array.len(), 1);
        assert_eq!(
            parsed_array[0]
                .deriver
                .as_ref()
                .map(database::types::nix_cache::NixDeriverName::as_str),
            Some("a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-cache-probe.drv")
        );
        assert_eq!(parsed_array[0].references.as_slice().len(), 1);
        assert_eq!(parsed_array[0].signatures.as_slice().len(), 1);

        let mismatched_key_json = r#"{
          "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key": {
            "path": "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-other",
            "narHash": "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
            "narSize": 168
          }
        }"#;
        assert!(
            crate::cache::import::parse_path_info_json(mismatched_key_json.as_bytes()).is_err()
        );

        let zero_size_json = r#"{
          "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key": {
            "narHash": "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
            "narSize": 0
          }
        }"#;
        assert!(crate::cache::import::parse_path_info_json(zero_size_json.as_bytes()).is_err());
    }

    const NIX_BASE32_ALPHABET: &[u8; 32] = b"0123456789abcdfghijklmnpqrsvwxyz";

    fn fake_path_info(index: usize, nar_group: usize) -> crate::cache::import::LocalPathInfo {
        let mut hash = String::with_capacity(32);
        let mut value = index;
        for _ in 0..32 {
            hash.push(char::from(NIX_BASE32_ALPHABET[value % 32]));
            value /= 32;
        }
        let store_path = database::types::nix_cache::NixStorePath::parse(format!(
            "/nix/store/{hash}-pkg-{index}"
        ))
        .unwrap();
        let mut nar_bytes = [0_u8; 32];
        let group_bytes = u64::try_from(nar_group).unwrap().to_be_bytes();
        nar_bytes[..8].copy_from_slice(&group_bytes);
        crate::cache::import::LocalPathInfo {
            store_path,
            nar_sha256: database::types::Sha256Digest::from(nar_bytes),
            nar_size: database::types::PositiveBigint::try_from(128).unwrap(),
            references: database::types::nix_cache::NixReferences::empty(),
            deriver: None,
            signatures: database::types::nix_cache::NixSignatures::empty(),
            ca: None,
        }
    }

    #[derive(Clone, Copy)]
    enum Failure {
        Prepare,
        Record,
    }

    #[derive(Default)]
    struct MockState {
        present: std::collections::BTreeSet<database::types::nix_cache::NixStoreHash>,
        nars: std::collections::BTreeMap<
            database::types::Sha256Digest,
            database::queries::nix_cache::NarInput,
        >,
        presence_batch_sizes: Vec<usize>,
        nar_batch_sizes: Vec<usize>,
        reused_nar_paths: Vec<String>,
        compressed_paths: Vec<String>,
        already_present_on_write:
            std::collections::BTreeSet<database::types::nix_cache::NixStoreHash>,
        failure: Option<Failure>,
        attempted_writes: Vec<String>,
        active_workers: usize,
        peak_workers: usize,
        started_workers: usize,
        wait_for_workers: usize,
    }

    #[derive(Clone)]
    struct MockBackend {
        state: std::sync::Arc<std::sync::Mutex<MockState>>,
        started: std::sync::Arc<std::sync::Condvar>,
    }

    impl MockBackend {
        fn new(state: MockState) -> Self {
            Self {
                state: std::sync::Arc::new(std::sync::Mutex::new(state)),
                started: std::sync::Arc::default(),
            }
        }
    }

    impl crate::cache::import::ImportBackend for MockBackend {
        type Prepared = database::types::Sha256Digest;

        fn find_present_store_hashes(
            &self,
            store_hashes: Vec<database::types::nix_cache::NixStoreHash>,
        ) -> impl Future<Output = Result<Vec<database::types::nix_cache::NixStoreHash>, String>>
        {
            assert!(
                store_hashes.len()
                    <= usize::from(database::queries::nix_cache::QUERY_MISSING_PATHS_MAX)
            );
            let mut guard = self.state.lock().unwrap();
            guard.presence_batch_sizes.push(store_hashes.len());
            let found =
                store_hashes.into_iter().filter(|hash| guard.present.contains(hash)).collect();
            std::future::ready(Ok(found))
        }

        fn find_nars_by_hashes(
            &self,
            hashes: Vec<database::types::Sha256Digest>,
        ) -> impl Future<Output = Result<Vec<database::queries::nix_cache::NarInput>, String>>
        {
            assert!(
                hashes.len() <= usize::from(database::queries::nix_cache::QUERY_MISSING_PATHS_MAX)
            );
            let mut guard = self.state.lock().unwrap();
            guard.nar_batch_sizes.push(hashes.len());
            let found =
                hashes.into_iter().filter_map(|hash| guard.nars.get(&hash).copied()).collect();
            std::future::ready(Ok(found))
        }

        fn prepare_nar(
            &self,
            info: &crate::cache::import::LocalPathInfo,
            existing_nar: Option<database::queries::nix_cache::NarInput>,
        ) -> Result<Self::Prepared, String> {
            let mut guard = self.state.lock().unwrap();
            guard.active_workers += 1;
            guard.started_workers += 1;
            guard.peak_workers = guard.peak_workers.max(guard.active_workers);
            if guard.started_workers == guard.wait_for_workers {
                self.started.notify_all();
            }
            if guard.started_workers < guard.wait_for_workers {
                let (state, timeout) = self
                    .started
                    .wait_timeout_while(guard, std::time::Duration::from_secs(5), |state| {
                        state.started_workers < state.wait_for_workers
                    })
                    .unwrap();
                assert!(!timeout.timed_out());
                guard = state;
            }
            guard.active_workers -= 1;
            if matches!(guard.failure, Some(Failure::Prepare)) {
                return Err(format!("{}: compression failed", info.store_path));
            }
            if existing_nar.is_some() {
                guard.reused_nar_paths.push(info.store_path.as_str().to_owned());
            } else {
                guard.compressed_paths.push(info.store_path.as_str().to_owned());
            }
            Ok(info.nar_sha256)
        }

        fn record_path(
            &self,
            info: crate::cache::import::LocalPathInfo,
            nar: &mut Self::Prepared,
        ) -> impl Future<Output = Result<crate::cache::import::ImportPathOutcome, String>> {
            assert_eq!(*nar, info.nar_sha256);
            let mut guard = self.state.lock().unwrap();
            guard.attempted_writes.push(info.store_path.as_str().to_owned());
            if matches!(guard.failure, Some(Failure::Record)) {
                return std::future::ready(crate::cache::import::import_outcome(
                    &info.store_path,
                    features::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch,
                ));
            }
            guard.nars.insert(
                *nar,
                database::queries::nix_cache::NarInput {
                    nar_sha256: *nar,
                    nar_size: info.nar_size,
                    file_sha256: *nar,
                    file_size: database::types::PositiveBigint::try_from(64).unwrap(),
                    compression: database::types::nix_cache::NixNarCompression::Zstd,
                },
            );
            let store_hash = info.store_path.store_hash();
            if guard.already_present_on_write.contains(&store_hash) {
                guard.present.insert(store_hash);
                return std::future::ready(Ok(crate::cache::import::ImportPathOutcome::Skipped));
            }
            guard.present.insert(store_hash);
            std::future::ready(Ok(crate::cache::import::ImportPathOutcome::Imported))
        }
    }

    #[tokio::test]
    async fn records_the_locked_file_when_retention_invalidates_prefetched_metadata() {
        use crate::cache::import::ImportBackend as _;
        use sha2::Digest as _;

        let database = database::testing::test_database().await;
        let wait = database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap();
        let pool =
            database::testing::pool(database.url(), std::num::NonZeroU16::MIN, wait).unwrap();
        let cache_name = database::types::nix_cache::NixCacheName::parse("test").unwrap();
        let cache = database::within(
            database::Budget::of(1),
            features::nix_cache::ensure_cache(&pool, &seal::testing::cipher(), &cache_name),
        )
        .await
        .unwrap();
        let root = std::env::temp_dir().join(format!("cache-import-{}", uuid::Uuid::new_v4()));
        let store = crate::cache::store::LocalNarStore::new(root.clone());
        store.ensure_ready().unwrap();
        let backend =
            crate::cache::import::LiveImportBackend { pool, store, cache_id: cache.id, cache_name };
        let raw = [42_u8; 128];
        let hash = database::types::Sha256Digest::from(<[u8; 32]>::from(sha2::Sha256::digest(raw)));
        let mut first = fake_path_info(1, 0);
        first.nar_sha256 = hash;
        let mut second = fake_path_info(2, 0);
        second.nar_sha256 = hash;
        let compressed = zstd::stream::encode_all(raw.as_slice(), 3).unwrap();
        let file_sha256 = database::types::Sha256Digest::from(<[u8; 32]>::from(
            sha2::Sha256::digest(&compressed),
        ));
        let file_size =
            database::types::PositiveBigint::try_from(i64::try_from(compressed.len()).unwrap())
                .unwrap();
        let current = database::queries::nix_cache::NarInput {
            nar_sha256: hash,
            nar_size: first.nar_size,
            file_sha256,
            file_size,
            compression: database::types::nix_cache::NixNarCompression::Zstd,
        };
        let stale = database::queries::nix_cache::NarInput {
            file_sha256: database::types::Sha256Digest::from([0; 32]),
            ..current
        };
        assert_eq!(
            backend.store.write_compressed_nar_bytes(&hash, &compressed).unwrap(),
            crate::cache::store::PlacedNar::PlacedNew
        );
        let mut locked = backend.prepare_nar(&first, Some(stale)).unwrap();
        assert_eq!(
            backend.record_path(first.clone(), &mut locked).await.unwrap(),
            crate::cache::import::ImportPathOutcome::Imported
        );
        drop(locked);
        assert_eq!(backend.find_nars_by_hashes(vec![hash]).await.unwrap(), vec![current]);
        let mut locked = backend.prepare_nar(&second, Some(current)).unwrap();
        assert_eq!(
            backend.record_path(second, &mut locked).await.unwrap(),
            crate::cache::import::ImportPathOutcome::Imported
        );
        assert!(matches!(locked.metadata, crate::cache::import::MetadataSource::Prefetched(_)));
        assert_eq!(
            backend.record_path(first, &mut locked).await.unwrap(),
            crate::cache::import::ImportPathOutcome::Skipped
        );
        drop(locked);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn batches_presence_and_nar_reads_across_cold_mixed_and_warm_runs() {
        let closure: Vec<_> = (0..2_400).map(|index| fake_path_info(index, index / 2)).collect();
        let backend = MockBackend::new(MockState::default());

        let (cold_imported, cold_skipped) =
            crate::cache::import::run_import_pipeline(backend.clone(), closure.clone())
                .await
                .unwrap();
        assert_eq!(cold_imported, 2_400);
        assert_eq!(cold_skipped, 0);
        {
            let guard = backend.state.lock().unwrap();
            assert_eq!(guard.presence_batch_sizes, vec![1_024, 1_024, 352]);
            assert_eq!(guard.nar_batch_sizes, vec![1_024, 176]);
            assert_eq!(guard.compressed_paths.len(), 1_200);
            assert_eq!(guard.reused_nar_paths, Vec::<String>::new());
        }

        {
            let mut guard = backend.state.lock().unwrap();
            guard.presence_batch_sizes.clear();
            guard.nar_batch_sizes.clear();
            guard.compressed_paths.clear();
            guard.reused_nar_paths.clear();
        }

        let (warm_imported, warm_skipped) =
            crate::cache::import::run_import_pipeline(backend.clone(), closure.clone())
                .await
                .unwrap();
        assert_eq!(warm_imported, 0);
        assert_eq!(warm_skipped, 2_400);
        {
            let guard = backend.state.lock().unwrap();
            assert_eq!(guard.presence_batch_sizes, vec![1_024, 1_024, 352]);
            assert_eq!(guard.nar_batch_sizes, Vec::<usize>::new());
            assert_eq!(guard.compressed_paths, Vec::<String>::new());
            assert_eq!(guard.reused_nar_paths, Vec::<String>::new());
        }

        let mut mixed_closure = closure[..20].to_vec();
        let reused_nar_path = fake_path_info(5_000, 0);
        let brand_new_path = fake_path_info(5_001, 9_999);
        let raced_path = fake_path_info(5_002, 10_000);
        mixed_closure.push(reused_nar_path.clone());
        mixed_closure.push(brand_new_path.clone());
        mixed_closure.push(raced_path.clone());

        {
            let mut guard = backend.state.lock().unwrap();
            guard.presence_batch_sizes.clear();
            guard.nar_batch_sizes.clear();
            guard.compressed_paths.clear();
            guard.reused_nar_paths.clear();
            guard.already_present_on_write.insert(raced_path.store_path.store_hash());
        }

        let (mixed_imported, mixed_skipped) =
            crate::cache::import::run_import_pipeline(backend.clone(), mixed_closure)
                .await
                .unwrap();
        assert_eq!(mixed_imported, 2);
        assert_eq!(mixed_skipped, 21);
        {
            let guard = backend.state.lock().unwrap();
            assert_eq!(guard.presence_batch_sizes, vec![23]);
            assert_eq!(guard.nar_batch_sizes, vec![3]);
            assert_eq!(guard.reused_nar_paths, vec![reused_nar_path.store_path.as_str()]);
            assert_eq!(guard.compressed_paths.len(), 2);
        }
    }

    #[tokio::test]
    async fn bounds_worker_concurrency_to_four_and_aborts_cleanly_on_error() {
        let closure: Vec<_> = (0..16).map(|index| fake_path_info(index, index)).collect();
        let backend = MockBackend::new(MockState {
            wait_for_workers: crate::cache::import::IMPORT_CONCURRENCY_MAX,
            ..MockState::default()
        });

        let (imported, skipped) =
            crate::cache::import::run_import_pipeline(backend.clone(), closure.clone())
                .await
                .unwrap();
        assert_eq!(imported, 16);
        assert_eq!(skipped, 0);
        {
            let guard = backend.state.lock().unwrap();
            assert_eq!(guard.peak_workers, crate::cache::import::IMPORT_CONCURRENCY_MAX);
            assert_eq!(guard.active_workers, 0);
        }

        for failure in [Failure::Prepare, Failure::Record] {
            let failing_backend = MockBackend::new(MockState {
                wait_for_workers: crate::cache::import::IMPORT_CONCURRENCY_MAX,
                failure: Some(failure),
                ..MockState::default()
            });
            let error =
                crate::cache::import::run_import_pipeline(failing_backend.clone(), closure.clone())
                    .await
                    .unwrap_err();
            let guard = failing_backend.state.lock().unwrap();
            assert_eq!(guard.active_workers, 0);
            assert_eq!(guard.started_workers, crate::cache::import::IMPORT_CONCURRENCY_MAX);
            assert!(guard.present.is_empty());
            match failure {
                Failure::Prepare => {
                    assert!(error.contains("compression failed"));
                    assert_eq!(guard.attempted_writes.len(), 0);
                },
                Failure::Record => {
                    assert!(error.contains("existing NAR record disagrees"));
                    assert_eq!(guard.attempted_writes.len(), 1);
                    assert!(error.contains(&guard.attempted_writes[0]));
                },
            }
        }
    }
}
