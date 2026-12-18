use sha2::Digest as _;
use std::io::Read as _;
use std::io::Write as _;

pub const IMPORT_INPUT_PATHS_MAX: usize = 256;
pub const IMPORT_CLOSURE_PATHS_MAX: usize = 65_536;
const PATH_INFO_JSON_BYTES_MAX: usize = 64 * 1024 * 1024;
const STDERR_BYTES_MAX: usize = 64 * 1024;
const ZSTD_COMPRESSION_LEVEL: i32 = 3;
const DUMP_BUFFER_BYTES: usize = 64 * 1024;
const EINTR_RETRIES_MAX: u32 = 16;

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

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPathInfo {
    path: Option<String>,
    nar_hash: String,
    nar_size: u64,
    #[serde(default)]
    references: Vec<String>,
    deriver: Option<String>,
    #[serde(default)]
    signatures: Vec<String>,
    ca: Option<String>,
}

fn convert_raw_path_info(
    store_path_raw: String,
    raw: RawPathInfo,
) -> Result<LocalPathInfo, String> {
    let store_path = database::types::nix_cache::NixStorePath::parse(store_path_raw)
        .map_err(|error| format!("invalid store path: {error}"))?;
    let nar_sha256 = features::nix_cache::parse_nix_sha256(&raw.nar_hash)
        .map_err(|error| format!("{store_path}: invalid narHash: {error}"))?;
    if raw.nar_size > features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX {
        return Err(format!(
            "{store_path}: narSize {} exceeds maximum {}",
            raw.nar_size,
            features::nix_cache::CACHE_NAR_UNCOMPRESSED_BYTES_MAX
        ));
    }
    let nar_size_i64 =
        i64::try_from(raw.nar_size).map_err(|_| format!("{store_path}: narSize overflows i64"))?;
    let nar_size = database::types::PositiveBigint::try_from(nar_size_i64)
        .map_err(|_| format!("{store_path}: narSize must be positive"))?;
    let references = database::types::nix_cache::NixReferences::parse_and_sort(raw.references)
        .map_err(|error| format!("{store_path}: invalid references: {error}"))?;
    let deriver = match raw.deriver.as_deref() {
        None | Some("" | "unknown-deriver") => None,
        Some(value) => Some(
            database::types::nix_cache::NixDeriverName::from_store_path_or_basename(value)
                .map_err(|error| format!("{store_path}: invalid deriver {value:?}: {error}"))?,
        ),
    };
    let signatures = database::types::nix_cache::NixSignatures::parse(raw.signatures)
        .map_err(|error| format!("{store_path}: invalid signatures: {error}"))?;
    let ca = match raw.ca.as_deref() {
        None | Some("") => None,
        Some(value) => Some(
            database::types::nix_cache::NixCa::parse(value)
                .map_err(|error| format!("{store_path}: invalid ca: {error}"))?,
        ),
    };
    Ok(LocalPathInfo { store_path, nar_sha256, nar_size, references, deriver, signatures, ca })
}

pub fn parse_path_info_json(bytes: &[u8]) -> Result<Vec<LocalPathInfo>, String> {
    if bytes.len() > PATH_INFO_JSON_BYTES_MAX {
        return Err(format!("nix path-info output exceeded {PATH_INFO_JSON_BYTES_MAX} bytes"));
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| format!("nix path-info JSON: {error}"))?;
    let mut entries = Vec::new();
    match value {
        serde_json::Value::Object(map) => {
            if map.len() > IMPORT_CLOSURE_PATHS_MAX {
                return Err(format!(
                    "closure has {} paths, exceeding maximum {IMPORT_CLOSURE_PATHS_MAX}",
                    map.len()
                ));
            }
            for (path_key, item) in map {
                if item.is_null() {
                    return Err(format!(
                        "store path {path_key} is not valid in the local Nix store"
                    ));
                }
                let raw: RawPathInfo = serde_json::from_value(item)
                    .map_err(|error| format!("nix path-info entry for {path_key}: {error}"))?;
                if let Some(embedded_path) = &raw.path
                    && embedded_path != &path_key
                {
                    return Err(format!(
                        "nix path-info entry key {path_key} disagrees with path field \
                         {embedded_path}"
                    ));
                }
                entries.push(convert_raw_path_info(path_key, raw)?);
            }
        },
        serde_json::Value::Array(array) => {
            if array.len() > IMPORT_CLOSURE_PATHS_MAX {
                return Err(format!(
                    "closure has {} paths, exceeding maximum {IMPORT_CLOSURE_PATHS_MAX}",
                    array.len()
                ));
            }
            for item in array {
                let raw: RawPathInfo = serde_json::from_value(item)
                    .map_err(|error| format!("nix path-info array entry: {error}"))?;
                let path = raw
                    .path
                    .clone()
                    .ok_or_else(|| "nix path-info array entry missing 'path'".to_owned())?;
                entries.push(convert_raw_path_info(path, raw)?);
            }
        },
        _ => return Err("nix path-info JSON must be an object or array".to_owned()),
    }
    entries.sort_by(|left, right| left.store_path.cmp(&right.store_path));
    Ok(entries)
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
        read_bounded_bytes(stdout_pipe, PATH_INFO_JSON_BYTES_MAX)
            .map_err(|error| format!("reading nix path-info stdout: {error}"))?;
    if stdout_truncated {
        return Err(format!("nix path-info output exceeded {PATH_INFO_JSON_BYTES_MAX} bytes"));
    }
    let (status, stderr_text) =
        guard.wait_and_collect().map_err(|error| format!("waiting for nix path-info: {error}"))?;
    if !status.success() {
        return Err(format!("nix path-info exited with {status}: {stderr_text}"));
    }
    parse_path_info_json(&stdout_bytes)
}

struct HashingFileWriter {
    file: std::fs::File,
    hasher: sha2::Sha256,
    written: u64,
    max_bytes: u64,
}

impl HashingFileWriter {
    fn new(file: std::fs::File, max_bytes: u64) -> Self {
        Self { file, hasher: sha2::Sha256::new(), written: 0, max_bytes }
    }

    fn finish(self) -> Result<(database::types::Sha256Digest, u64), std::io::Error> {
        self.file.sync_all()?;
        let digest: [u8; database::types::SHA256_BYTES] = self.hasher.finalize().into();
        Ok((database::types::Sha256Digest::from(digest), self.written))
    }
}

impl std::io::Write for HashingFileWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let count = u64::try_from(buf.len()).unwrap_or(u64::MAX);
        let next = self.written.saturating_add(count);
        if next > self.max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "compressed NAR exceeds maximum allowed size",
            ));
        }
        self.file.write_all(buf)?;
        self.hasher.update(buf);
        self.written = next;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn dump_and_compress_nar(
    store: &crate::cache::store::LocalNarStore,
    info: &LocalPathInfo,
) -> Result<(database::types::Sha256Digest, database::types::PositiveBigint), String> {
    let (temp_path, temp_file) = store
        .allocate_temp_file()
        .map_err(|error| format!("{}: creating temporary NAR file: {error}", info.store_path))?;
    let outcome = dump_and_compress_into_file(&temp_path, temp_file, store, info);
    if outcome.is_err() {
        drop(std::fs::remove_file(&temp_path));
    }
    outcome
}

fn dump_and_compress_into_file(
    temp_path: &std::path::Path,
    temp_file: std::fs::File,
    store: &crate::cache::store::LocalNarStore,
    info: &LocalPathInfo,
) -> Result<(database::types::Sha256Digest, database::types::PositiveBigint), String> {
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

    let writer = HashingFileWriter::new(temp_file, features::nix_cache::CACHE_NAR_BYTES_MAX);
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
    let (file_sha256, compressed_bytes) = hashing_writer
        .finish()
        .map_err(|error| format!("{}: syncing compressed NAR: {error}", info.store_path))?;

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

    match store
        .place_compressed_nar_from_temp(temp_path, &info.nar_sha256)
        .map_err(|error| format!("{}: storing compressed NAR: {error}", info.store_path))?
    {
        crate::cache::store::PlacedNar::PlacedNew => Ok((file_sha256, file_size)),
        crate::cache::store::PlacedNar::AlreadyExisted { file_sha256, file_size } => {
            Ok((file_sha256, file_size))
        },
    }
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
    let guard = store
        .lock(crate::cache::store::LockMode::Shared)
        .await
        .map_err(|error| error.to_string())?;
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

    let mut imported = 0_usize;
    let mut skipped = 0_usize;
    for info in closure {
        let store_hash = info.store_path.store_hash();
        let presence = database::within(
            database::Budget::of(1),
            features::nix_cache::check_store_hash_present(pool, cache.id, &store_hash),
        )
        .await
        .map_err(|error| format!("{}: checking cache presence: {error}", info.store_path))?;
        if presence == features::nix_cache::StorePathPresenceOutcome::Present {
            skipped += 1;
            continue;
        }

        let existing = database::within(
            database::Budget::of(1),
            features::nix_cache::find_existing_nar(pool, &info.nar_sha256),
        )
        .await
        .map_err(|error| format!("{}: checking existing NAR: {error}", info.store_path))?;
        let (file_sha256, file_size) = match existing {
            features::nix_cache::ExistingNarOutcome::Found(nar)
                if store.nar_exists(&info.nar_sha256).map_err(|error| {
                    format!("{}: checking NAR file: {error}", info.store_path)
                })? =>
            {
                (nar.file_sha256, nar.file_size)
            },
            features::nix_cache::ExistingNarOutcome::Found(_)
            | features::nix_cache::ExistingNarOutcome::Missing => {
                let store_clone = store.clone();
                let info_clone = info.clone();
                tokio::task::spawn_blocking(move || {
                    dump_and_compress_nar(&store_clone, &info_clone)
                })
                .await
                .map_err(|error| {
                    format!("{}: NAR compression task failed: {error}", info.store_path)
                })??
            },
        };

        let input = database::queries::nix_cache::RecordNarinfoInput {
            cache_id: cache.id,
            store_path: info.store_path.clone(),
            nar_sha256: info.nar_sha256,
            nar_size: info.nar_size,
            file_sha256,
            file_size,
            compression: database::types::nix_cache::NixNarCompression::Zstd,
            deriver: info.deriver,
            references_basenames: info.references,
            signatures: info.signatures,
            ca: info.ca,
        };
        match database::within(
            database::Budget::of(1),
            features::nix_cache::record_narinfo(pool, input),
        )
        .await
        .map_err(|error| format!("{}: recording narinfo: {error}", info.store_path))?
        {
            features::nix_cache::RecordNarinfoOutcome::Inserted => imported += 1,
            features::nix_cache::RecordNarinfoOutcome::AlreadyPresent => skipped += 1,
            features::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch => {
                return Err(format!(
                    "{}: existing NAR record disagrees with compressed file metadata",
                    info.store_path
                ));
            },
        }
    }

    drop(guard);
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
}
