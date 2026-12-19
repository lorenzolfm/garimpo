use sha2::Digest as _;
use std::io::Read as _;
use std::io::Write as _;

pub const ARTIFACT_PAYLOAD_BYTES_MAX: usize = 16_777_216;
pub const ARTIFACTS_PER_JOB_MAX: usize = 64;
pub const ARCHIVE_UNCOMPRESSED_BYTES_MAX: usize = 128 * 1024 * 1024;
pub const ARCHIVE_ENTRIES_MAX: usize = 4_096;
const WALK_FILES_MAX: usize = 16_384;
const WALK_DEPTH_MAX: usize = 64;
const TAR_BLOCK_SIZE: usize = 512;
const ZSTD_LEVEL: i32 = 3;

const _: () = assert!(ARTIFACT_PAYLOAD_BYTES_MAX > 0);
const _: () = assert!(ARTIFACTS_PER_JOB_MAX > 0);
const _: () = assert!(ARCHIVE_UNCOMPRESSED_BYTES_MAX >= ARTIFACT_PAYLOAD_BYTES_MAX);
const _: () = assert!(TAR_BLOCK_SIZE == 512);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedStepArtifact {
    pub relative_path: String,
    pub payload: Vec<u8>,
    pub sha256: [u8; 32],
    pub metadata_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepArtifactError {
    InvalidPath { path: String, reason: &'static str },
    SymlinkRejected(String),
    PayloadTooLarge { path: String, bytes: usize, max_bytes: usize },
    TooManyArtifacts { count: usize, max: usize },
    ArchiveTooLarge { max_bytes: usize },
    InvalidArchive(String),
    Io(String),
}

impl std::fmt::Display for StepArtifactError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPath { path, reason } => {
                write!(f, "unsafe artifact path {path:?}: {reason}")
            },
            Self::SymlinkRejected(path) => {
                write!(f, "refusing to follow symlink in artifact path {path:?}")
            },
            Self::PayloadTooLarge { path, bytes, max_bytes } => {
                write!(
                    f,
                    "step artifact {path:?} is {bytes} bytes, exceeding the {max_bytes}-byte limit"
                )
            },
            Self::TooManyArtifacts { count, max } => {
                write!(f, "step produced {count} artifacts, exceeding the {max}-artifact job limit")
            },
            Self::ArchiveTooLarge { max_bytes } => {
                write!(f, "step artifact archive exceeds {max_bytes}-byte uncompressed limit")
            },
            Self::InvalidArchive(message) => write!(f, "invalid step artifact archive: {message}"),
            Self::Io(message) => write!(f, "step artifact I/O error: {message}"),
        }
    }
}

impl std::error::Error for StepArtifactError {}

#[must_use]
pub fn matches_glob(pattern: &str, path: &str) -> bool {
    let glob_parts: Vec<&str> = pattern.split('/').collect();
    let candidate_parts: Vec<&str> = path.split('/').collect();
    match_segments(&glob_parts, &candidate_parts)
}

fn match_segments(pat: &[&str], path: &[&str]) -> bool {
    let Some((first_pat, rest_pat)) = pat.split_first() else {
        return path.is_empty();
    };
    if *first_pat == "**" {
        if match_segments(rest_pat, path) {
            return true;
        }
        if let Some((_, rest_path)) = path.split_first() {
            return match_segments(pat, rest_path);
        }
        return false;
    }
    let Some((first_path, rest_path)) = path.split_first() else {
        return false;
    };
    match_segment(first_pat, first_path) && match_segments(rest_pat, rest_path)
}

fn match_segment(pattern: &str, text: &str) -> bool {
    let pat = pattern.as_bytes();
    let input = text.as_bytes();
    let mut pi = 0;
    let mut ti = 0;
    let mut star_pattern_idx: Option<usize> = None;
    let mut star_input_idx = 0;

    while ti < input.len() {
        if pi < pat.len() && (pat[pi] == b'?' || pat[pi] == input[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == b'*' {
            star_pattern_idx = Some(pi);
            pi += 1;
            star_input_idx = ti;
        } else if let Some(sp) = star_pattern_idx {
            pi = sp + 1;
            star_input_idx += 1;
            ti = star_input_idx;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == b'*' {
        pi += 1;
    }
    pi == pat.len()
}

pub fn validate_safe_relative_path(raw: &str) -> Result<String, StepArtifactError> {
    if raw.is_empty() || raw.len() > crate::config::MAX_ARTIFACT_PATH_LEN {
        return Err(StepArtifactError::InvalidPath {
            path: raw.to_owned(),
            reason: "path must be 1..=255 bytes",
        });
    }
    if raw.starts_with('/') || raw.contains('\\') || raw.bytes().any(|b| b == 0 || b < 0x20) {
        return Err(StepArtifactError::InvalidPath {
            path: raw.to_owned(),
            reason: "path must be a relative POSIX path without control characters",
        });
    }
    let mut segments = Vec::new();
    for segment in raw.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(StepArtifactError::InvalidPath {
                path: raw.to_owned(),
                reason: "path must not contain empty, '.', or '..' segments",
            });
        }
        segments.push(segment);
    }
    Ok(segments.join("/"))
}

fn check_no_symlinks_under(
    root: &std::path::Path,
    relative: &str,
) -> Result<std::path::PathBuf, StepArtifactError> {
    let safe = validate_safe_relative_path(relative)?;
    let mut current = root.to_path_buf();
    for segment in safe.split('/') {
        current.push(segment);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(StepArtifactError::SymlinkRejected(safe));
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(StepArtifactError::Io(error.to_string())),
        }
    }
    Ok(current)
}

fn walk_workspace_files(workspace: &std::path::Path) -> Result<Vec<String>, StepArtifactError> {
    let mut files = Vec::new();
    let mut stack: Vec<(std::path::PathBuf, String, usize)> =
        vec![(workspace.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = stack.pop() {
        if depth > WALK_DEPTH_MAX {
            continue;
        }
        let entries =
            std::fs::read_dir(&dir).map_err(|error| StepArtifactError::Io(error.to_string()))?;
        let mut children = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| StepArtifactError::Io(error.to_string()))?;
            children.push(entry);
        }
        children.sort_by_key(std::fs::DirEntry::file_name);
        for entry in children {
            let name_os = entry.file_name();
            let Some(name) = name_os.to_str() else {
                continue;
            };
            if name == ".git" {
                continue;
            }
            let file_type =
                entry.file_type().map_err(|error| StepArtifactError::Io(error.to_string()))?;
            if file_type.is_symlink() {
                continue;
            }
            let rel = if prefix.is_empty() { name.to_owned() } else { format!("{prefix}/{name}") };
            if file_type.is_dir() {
                stack.push((entry.path(), rel, depth + 1));
            } else if file_type.is_file() && files.len() < WALK_FILES_MAX {
                files.push(rel);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn collect_rule_files(
    workspace: &std::path::Path,
    all_files: &[String],
    patterns: &[crate::config::ArtifactPathPattern],
) -> Result<(Vec<String>, bool), StepArtifactError> {
    let mut matched = std::collections::BTreeSet::new();
    let mut matched_directory = false;

    for pattern in patterns {
        let pat = pattern.as_str();
        if !pat.contains('*') && !pat.contains('?') {
            let candidate = check_no_symlinks_under(workspace, pat)?;
            match std::fs::symlink_metadata(&candidate) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(StepArtifactError::SymlinkRejected(pat.to_owned()));
                },
                Ok(meta) if meta.file_type().is_file() => {
                    matched.insert(pat.to_owned());
                },
                Ok(meta) if meta.file_type().is_dir() => {
                    matched_directory = true;
                    let dir_prefix = format!("{pat}/");
                    for file in all_files {
                        if file.starts_with(&dir_prefix) {
                            matched.insert(file.clone());
                        }
                    }
                },
                Ok(_) => {},
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
                Err(error) => return Err(StepArtifactError::Io(error.to_string())),
            }
        } else {
            for file in all_files {
                if matches_glob(pat, file) {
                    matched.insert(file.clone());
                }
            }
        }
    }
    Ok((matched.into_iter().collect(), matched_directory))
}

fn read_regular_file_bounded(
    workspace: &std::path::Path,
    rel: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, StepArtifactError> {
    let path = check_no_symlinks_under(workspace, rel)?;
    let meta = std::fs::symlink_metadata(&path)
        .map_err(|error| StepArtifactError::Io(error.to_string()))?;
    if meta.file_type().is_symlink() {
        return Err(StepArtifactError::SymlinkRejected(rel.to_owned()));
    }
    if !meta.file_type().is_file() {
        return Err(StepArtifactError::InvalidPath {
            path: rel.to_owned(),
            reason: "expected regular file",
        });
    }
    let declared = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    if declared > max_bytes {
        return Err(StepArtifactError::PayloadTooLarge {
            path: rel.to_owned(),
            bytes: declared,
            max_bytes,
        });
    }
    let file =
        std::fs::File::open(&path).map_err(|error| StepArtifactError::Io(error.to_string()))?;
    let cap = u64::try_from(max_bytes.saturating_add(1)).unwrap_or(u64::MAX);
    let mut bytes = Vec::with_capacity(declared.min(max_bytes));
    file.take(cap)
        .read_to_end(&mut bytes)
        .map_err(|error| StepArtifactError::Io(error.to_string()))?;
    if bytes.len() > max_bytes {
        return Err(StepArtifactError::PayloadTooLarge {
            path: rel.to_owned(),
            bytes: bytes.len(),
            max_bytes,
        });
    }
    Ok(bytes)
}

pub fn collect_step_artifacts(
    workspace: &std::path::Path,
    step_name: &str,
    rules: &[&crate::config::ArtifactUploadSpec],
) -> Result<Vec<PreparedStepArtifact>, StepArtifactError> {
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let all_files = walk_workspace_files(workspace)?;
    let mut prepared = Vec::new();
    let mut seen_paths = std::collections::BTreeSet::new();

    for rule in rules {
        let (matched, matched_directory) = collect_rule_files(workspace, &all_files, &rule.paths)?;
        if matched.is_empty() {
            continue;
        }
        let pack_archive = rule.name.is_some() && (matched.len() > 1 || matched_directory);

        if pack_archive {
            let Some(artifact_name) = rule.name.as_ref() else {
                unreachable!("pack_archive requires rule.name");
            };
            let archive_path = format!("{}.tar.zst", artifact_name.as_str());
            let mut entries = Vec::with_capacity(matched.len());
            let mut uncompressed_total: usize = 0;
            for rel in &matched {
                let remaining = ARCHIVE_UNCOMPRESSED_BYTES_MAX.saturating_sub(uncompressed_total);
                let content =
                    read_regular_file_bounded(workspace, rel, remaining).map_err(|e| match e {
                        StepArtifactError::PayloadTooLarge { .. } => {
                            StepArtifactError::ArchiveTooLarge {
                                max_bytes: ARCHIVE_UNCOMPRESSED_BYTES_MAX,
                            }
                        },
                        other => other,
                    })?;
                uncompressed_total = uncompressed_total.saturating_add(content.len());
                entries.push((rel.clone(), content));
            }
            let payload = pack_tar_zst(&entries)?;
            if payload.len() > ARTIFACT_PAYLOAD_BYTES_MAX {
                return Err(StepArtifactError::PayloadTooLarge {
                    path: archive_path,
                    bytes: payload.len(),
                    max_bytes: ARTIFACT_PAYLOAD_BYTES_MAX,
                });
            }
            if !seen_paths.insert(archive_path.clone()) {
                continue;
            }
            if prepared.len() >= ARTIFACTS_PER_JOB_MAX {
                return Err(StepArtifactError::TooManyArtifacts {
                    count: prepared.len() + 1,
                    max: ARTIFACTS_PER_JOB_MAX,
                });
            }
            let sha256: [u8; 32] = sha2::Sha256::digest(&payload).into();
            let metadata_json = serde_json::json!({
                "step": step_name,
                "artifact_name": artifact_name.as_str(),
                "archive": true,
                "file_count": entries.len(),
            })
            .to_string();
            prepared.push(PreparedStepArtifact {
                relative_path: archive_path,
                payload,
                sha256,
                metadata_json,
            });
        } else {
            for rel in &matched {
                if !seen_paths.insert(rel.clone()) {
                    continue;
                }
                if prepared.len() >= ARTIFACTS_PER_JOB_MAX {
                    return Err(StepArtifactError::TooManyArtifacts {
                        count: prepared.len() + 1,
                        max: ARTIFACTS_PER_JOB_MAX,
                    });
                }
                let payload =
                    read_regular_file_bounded(workspace, rel, ARTIFACT_PAYLOAD_BYTES_MAX)?;
                let sha256: [u8; 32] = sha2::Sha256::digest(&payload).into();
                let mut meta = serde_json::Map::new();
                meta.insert("step".to_owned(), serde_json::json!(step_name));
                meta.insert("archive".to_owned(), serde_json::json!(false));
                if let Some(artifact_name) = rule.name.as_ref() {
                    meta.insert(
                        "artifact_name".to_owned(),
                        serde_json::json!(artifact_name.as_str()),
                    );
                }
                let metadata_json = serde_json::Value::Object(meta).to_string();
                prepared.push(PreparedStepArtifact {
                    relative_path: rel.clone(),
                    payload,
                    sha256,
                    metadata_json,
                });
            }
        }
    }

    Ok(prepared)
}

pub fn pack_tar_zst(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, StepArtifactError> {
    if entries.len() > ARCHIVE_ENTRIES_MAX {
        return Err(StepArtifactError::InvalidArchive(format!(
            "too many files in archive (maximum {ARCHIVE_ENTRIES_MAX})"
        )));
    }
    let mut tar_bytes = Vec::new();
    for (rel_path, content) in entries {
        let safe = validate_safe_relative_path(rel_path)?;
        let header = build_ustar_header(&safe, content.len())?;
        tar_bytes.extend_from_slice(&header);
        tar_bytes.extend_from_slice(content);
        let remainder = content.len() % TAR_BLOCK_SIZE;
        if remainder != 0 {
            tar_bytes.resize(tar_bytes.len() + (TAR_BLOCK_SIZE - remainder), 0);
        }
    }
    tar_bytes.resize(tar_bytes.len() + TAR_BLOCK_SIZE * 2, 0);
    zstd::stream::encode_all(std::io::Cursor::new(tar_bytes), ZSTD_LEVEL)
        .map_err(|error| StepArtifactError::InvalidArchive(format!("zstd compress: {error}")))
}

pub fn unpack_tar_zst(compressed: &[u8]) -> Result<Vec<(String, Vec<u8>)>, StepArtifactError> {
    let decoder = zstd::stream::read::Decoder::new(std::io::Cursor::new(compressed))
        .map_err(|error| StepArtifactError::InvalidArchive(format!("zstd init: {error}")))?;
    let cap = u64::try_from(ARCHIVE_UNCOMPRESSED_BYTES_MAX.saturating_add(1)).unwrap_or(u64::MAX);
    let mut tar_bytes = Vec::new();
    decoder
        .take(cap)
        .read_to_end(&mut tar_bytes)
        .map_err(|error| StepArtifactError::InvalidArchive(format!("zstd decompress: {error}")))?;
    if tar_bytes.len() > ARCHIVE_UNCOMPRESSED_BYTES_MAX {
        return Err(StepArtifactError::ArchiveTooLarge {
            max_bytes: ARCHIVE_UNCOMPRESSED_BYTES_MAX,
        });
    }
    if !tar_bytes.len().is_multiple_of(TAR_BLOCK_SIZE) {
        return Err(StepArtifactError::InvalidArchive(
            "tar stream length is not a multiple of 512 bytes".to_owned(),
        ));
    }

    let mut offset = 0;
    let mut entries = Vec::new();
    while offset + TAR_BLOCK_SIZE <= tar_bytes.len() {
        let header = &tar_bytes[offset..offset + TAR_BLOCK_SIZE];
        offset += TAR_BLOCK_SIZE;
        if header.iter().all(|&b| b == 0) {
            break;
        }
        verify_ustar_checksum(header)?;
        let typeflag = header[156];
        if typeflag != b'0' && typeflag != 0 {
            return Err(StepArtifactError::InvalidArchive(format!(
                "unsupported tar entry type {typeflag:#x}; only regular files are allowed"
            )));
        }
        let name = parse_ustar_path(header)?;
        let safe = validate_safe_relative_path(&name)?;
        let size = parse_tar_octal(&header[124..136])?;
        if entries.len() >= ARCHIVE_ENTRIES_MAX {
            return Err(StepArtifactError::InvalidArchive(format!(
                "archive exceeds maximum of {ARCHIVE_ENTRIES_MAX} entries"
            )));
        }
        let end = offset.checked_add(size).ok_or_else(|| {
            StepArtifactError::InvalidArchive("tar entry size overflow".to_owned())
        })?;
        if end > tar_bytes.len() {
            return Err(StepArtifactError::InvalidArchive("truncated tar entry".to_owned()));
        }
        entries.push((safe, tar_bytes[offset..end].to_vec()));
        let padded = size.div_ceil(TAR_BLOCK_SIZE).saturating_mul(TAR_BLOCK_SIZE);
        offset = offset.saturating_add(padded);
    }
    Ok(entries)
}

fn build_ustar_header(path: &str, size: usize) -> Result<[u8; TAR_BLOCK_SIZE], StepArtifactError> {
    let (prefix, name) = split_ustar_path(path)?;
    let mut header = [0_u8; TAR_BLOCK_SIZE];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    let size_octal = format!("{size:011o}\0");
    if size_octal.len() != 12 {
        return Err(StepArtifactError::InvalidArchive("entry size exceeds tar limit".to_owned()));
    }
    header[124..136].copy_from_slice(size_octal.as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    if !prefix.is_empty() {
        header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    let checksum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    let checksum_str = format!("{checksum:06o}\0 ");
    header[148..156].copy_from_slice(checksum_str.as_bytes());
    Ok(header)
}

fn split_ustar_path(path: &str) -> Result<(&str, &str), StepArtifactError> {
    if path.len() <= 100 {
        return Ok(("", path));
    }
    for (idx, ch) in path.char_indices() {
        if ch == '/' {
            let prefix = &path[..idx];
            let name = &path[idx + 1..];
            if prefix.len() <= 155 && !name.is_empty() && name.len() <= 100 {
                return Ok((prefix, name));
            }
        }
    }
    Err(StepArtifactError::InvalidPath {
        path: path.to_owned(),
        reason: "path cannot fit in POSIX ustar header",
    })
}

fn verify_ustar_checksum(header: &[u8]) -> Result<(), StepArtifactError> {
    let expected = parse_tar_octal(&header[148..156])?;
    let mut actual: usize = 0;
    for (idx, &byte) in header.iter().enumerate() {
        let value = if (148..156).contains(&idx) { b' ' } else { byte };
        actual = actual.saturating_add(usize::from(value));
    }
    if actual != expected {
        return Err(StepArtifactError::InvalidArchive("tar header checksum mismatch".to_owned()));
    }
    Ok(())
}

fn parse_ustar_path(header: &[u8]) -> Result<String, StepArtifactError> {
    let name = read_nul_terminated(&header[..100])?;
    let prefix = read_nul_terminated(&header[345..500])?;
    if prefix.is_empty() { Ok(name.to_owned()) } else { Ok(format!("{prefix}/{name}")) }
}

fn read_nul_terminated(bytes: &[u8]) -> Result<&str, StepArtifactError> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end])
        .map_err(|_| StepArtifactError::InvalidArchive("non-UTF-8 tar path".to_owned()))
}

fn parse_tar_octal(field: &[u8]) -> Result<usize, StepArtifactError> {
    let text = read_nul_terminated(field)?.trim();
    if text.is_empty() {
        return Ok(0);
    }
    usize::from_str_radix(text, 8)
        .map_err(|_| StepArtifactError::InvalidArchive(format!("invalid octal field {text:?}")))
}

#[must_use]
pub fn artifact_matches_download_name(
    relative_path: &str,
    metadata_json: &str,
    expected_name: &str,
) -> bool {
    if let Ok(serde_json::Value::Object(map)) =
        serde_json::from_str::<serde_json::Value>(metadata_json)
        && map
            .get("artifact_name")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|name| name == expected_name)
    {
        return true;
    }
    relative_path == expected_name || relative_path == format!("{expected_name}.tar.zst")
}

#[must_use]
pub fn is_archive_artifact(relative_path: &str, metadata_json: &str) -> bool {
    if let Ok(serde_json::Value::Object(map)) =
        serde_json::from_str::<serde_json::Value>(metadata_json)
        && let Some(archive) = map.get("archive").and_then(serde_json::Value::as_bool)
    {
        return archive;
    }
    relative_path.ends_with(".tar.zst")
}

pub fn extract_downloaded_artifact(
    workspace: &std::path::Path,
    target_subdir: Option<&str>,
    relative_path: &str,
    metadata_json: &str,
    payload: &[u8],
) -> Result<usize, StepArtifactError> {
    let dest_root = match target_subdir {
        Some(subdir) => {
            let safe_sub = validate_safe_relative_path(subdir)?;
            create_dirs_safely(workspace, &safe_sub)?
        },
        None => workspace.to_path_buf(),
    };
    if is_archive_artifact(relative_path, metadata_json) {
        let entries = unpack_tar_zst(payload)?;
        for (entry_path, content) in &entries {
            write_file_safely(&dest_root, entry_path, content)?;
        }
        Ok(entries.len())
    } else {
        write_file_safely(&dest_root, relative_path, payload)?;
        Ok(1)
    }
}

fn create_dirs_safely(
    root: &std::path::Path,
    relative_dir: &str,
) -> Result<std::path::PathBuf, StepArtifactError> {
    let safe = validate_safe_relative_path(relative_dir)?;
    let mut current = root.to_path_buf();
    for segment in safe.split('/') {
        current.push(segment);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(StepArtifactError::SymlinkRejected(safe));
                }
                if !meta.file_type().is_dir() {
                    return Err(StepArtifactError::InvalidPath {
                        path: safe,
                        reason: "path component exists and is not a directory",
                    });
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&current)
                    .map_err(|err| StepArtifactError::Io(err.to_string()))?;
            },
            Err(error) => return Err(StepArtifactError::Io(error.to_string())),
        }
    }
    Ok(current)
}

fn write_file_safely(
    root: &std::path::Path,
    relative_path: &str,
    content: &[u8],
) -> Result<(), StepArtifactError> {
    let safe = validate_safe_relative_path(relative_path)?;
    let target = if let Some((parent, file_name)) = safe.rsplit_once('/') {
        let dir = create_dirs_safely(root, parent)?;
        dir.join(file_name)
    } else {
        root.join(&safe)
    };
    if let Ok(meta) = std::fs::symlink_metadata(&target)
        && meta.file_type().is_symlink()
    {
        return Err(StepArtifactError::SymlinkRejected(safe));
    }
    let mut file =
        std::fs::File::create(&target).map_err(|error| StepArtifactError::Io(error.to_string()))?;
    file.write_all(content).map_err(|error| StepArtifactError::Io(error.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn glob_matches_single_double_star_and_question() {
        assert!(super::matches_glob("target/*.xml", "target/junit.xml"));
        assert!(!super::matches_glob("target/*.xml", "target/sub/junit.xml"));
        assert!(super::matches_glob("target/**/*.xml", "target/junit.xml"));
        assert!(super::matches_glob("target/**/*.xml", "target/a/b/junit.xml"));
        assert!(super::matches_glob("logs/run-?.txt", "logs/run-1.txt"));
        assert!(!super::matches_glob("logs/run-?.txt", "logs/run-12.txt"));
    }

    #[test]
    fn path_validation_rejects_traversal_and_absolute() {
        assert!(super::validate_safe_relative_path("/etc/passwd").is_err());
        assert!(super::validate_safe_relative_path("../escape").is_err());
        assert!(super::validate_safe_relative_path("a/../b").is_err());
        assert!(super::validate_safe_relative_path("a\\b").is_err());
        assert_eq!(
            super::validate_safe_relative_path("dist/app.bin"),
            Ok("dist/app.bin".to_owned())
        );
    }

    #[test]
    fn tar_zst_round_trips_multiple_files() {
        let entries = vec![
            ("dist/app".to_owned(), b"binary-bytes".to_vec()),
            ("dist/nested/report.json".to_owned(), br#"{"ok":true}"#.to_vec()),
        ];
        let packed = super::pack_tar_zst(&entries).unwrap();
        let unpacked = super::unpack_tar_zst(&packed).unwrap();
        assert_eq!(unpacked, entries);
    }

    #[test]
    fn collect_and_extract_named_directory_archive() {
        let dir = std::env::temp_dir().join(format!("garimpo-art-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("out/sub")).unwrap();
        std::fs::write(dir.join("out/a.txt"), b"alpha").unwrap();
        std::fs::write(dir.join("out/sub/b.txt"), b"beta").unwrap();

        let rule = crate::config::ArtifactUploadSpec {
            name: Some(crate::config::ArtifactName::parse("build", "bundle").unwrap()),
            paths: vec![crate::config::ArtifactPathPattern::parse("build", "out").unwrap()],
            when: crate::config::StepWhenStatus::OnSuccess,
        };
        let prepared = super::collect_step_artifacts(&dir, "build", &[&rule]).unwrap();
        assert_eq!(prepared.len(), 1);
        assert_eq!(prepared[0].relative_path, "bundle.tar.zst");

        let dest = std::env::temp_dir().join(format!("garimpo-dest-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dest).unwrap();
        let extracted = super::extract_downloaded_artifact(
            &dest,
            Some("imported"),
            &prepared[0].relative_path,
            &prepared[0].metadata_json,
            &prepared[0].payload,
        )
        .unwrap();
        assert_eq!(extracted, 2);
        assert_eq!(std::fs::read(dest.join("imported/out/a.txt")).unwrap(), b"alpha");
        assert_eq!(std::fs::read(dest.join("imported/out/sub/b.txt")).unwrap(), b"beta");

        drop(std::fs::remove_dir_all(&dir));
        drop(std::fs::remove_dir_all(&dest));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escaping_workspace() {
        let dir = std::env::temp_dir().join(format!("garimpo-sym-{}", uuid::Uuid::new_v4()));
        let outside = std::env::temp_dir().join(format!("garimpo-out-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&outside, b"secret").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("leak.txt")).unwrap();

        let rule = crate::config::ArtifactUploadSpec {
            name: None,
            paths: vec![crate::config::ArtifactPathPattern::parse("build", "leak.txt").unwrap()],
            when: crate::config::StepWhenStatus::OnSuccess,
        };
        let err = super::collect_step_artifacts(&dir, "build", &[&rule]).unwrap_err();
        assert!(matches!(err, super::StepArtifactError::SymlinkRejected(_)));

        drop(std::fs::remove_dir_all(&dir));
        drop(std::fs::remove_file(&outside));
    }
}
