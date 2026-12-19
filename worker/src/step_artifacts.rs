use sha2::Digest as _;
use std::io::Read as _;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;

pub const ARTIFACT_PAYLOAD_BYTES_MAX: usize = 16_777_216;
pub const ARTIFACTS_PER_JOB_MAX: usize = 64;
pub const ARCHIVE_UNCOMPRESSED_BYTES_MAX: usize = 128 * 1024 * 1024;
pub const ARCHIVE_ENTRIES_MAX: usize = 4_096;
const WALK_ENTRIES_MAX: usize = 100_000;
const WALK_DEPTH_MAX: usize = 64;
const TAR_BLOCK_SIZE: usize = 512;
const TAR_TRAILER_SIZE: usize = TAR_BLOCK_SIZE * 2;
const ZSTD_LEVEL: i32 = 3;
const MODE_REGULAR: u32 = 0o644;
const MODE_EXECUTABLE: u32 = 0o755;
const MODE_EXECUTE_BITS: u32 = 0o111;

const _: () = assert!(ARTIFACT_PAYLOAD_BYTES_MAX > 0);
const _: () = assert!(ARTIFACTS_PER_JOB_MAX > 0);
const _: () = assert!(ARCHIVE_UNCOMPRESSED_BYTES_MAX >= ARTIFACT_PAYLOAD_BYTES_MAX);
const _: () = assert!(ARCHIVE_UNCOMPRESSED_BYTES_MAX.is_multiple_of(TAR_BLOCK_SIZE));
const _: () = assert!(TAR_BLOCK_SIZE == 512);
const _: () = assert!(MODE_REGULAR & MODE_EXECUTE_BITS == 0);
const _: () = assert!(MODE_EXECUTABLE & MODE_EXECUTE_BITS == MODE_EXECUTE_BITS);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StepArtifactMetadata {
    pub step: String,
    pub artifact_name: Option<String>,
    #[serde(flatten)]
    pub content: StepArtifactContent,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "content", rename_all = "snake_case")]
pub enum StepArtifactContent {
    File { path: String, executable: bool },
    Archive { file_count: usize },
}

impl StepArtifactMetadata {
    pub fn parse(json: &str) -> Result<Self, StepArtifactError> {
        serde_json::from_str(json)
            .map_err(|error| StepArtifactError::InvalidMetadata(error.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannedStepArtifact {
    File { name: Option<crate::config::ArtifactName>, path: String },
    Archive { name: crate::config::ArtifactName, paths: Vec<String> },
}

impl PlannedStepArtifact {
    #[must_use]
    pub fn relative_path(&self, attempt: u32) -> String {
        let prefix = format!("step-artifacts/attempt-{attempt}");
        match self {
            Self::File { name: None, path } => format!("{prefix}/files/{path}"),
            Self::File { name: Some(name), path } => format!("{prefix}/named/{name}/{path}"),
            Self::Archive { name, .. } => format!("{prefix}/named/{name}/{name}.tar.zst"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedStepArtifact {
    pub payload: Vec<u8>,
    pub sha256: [u8; 32],
    pub metadata: StepArtifactMetadata,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepArtifactError {
    InvalidPath { path: String, reason: &'static str },
    SymlinkRejected(String),
    PayloadTooLarge { path: String, bytes: usize, max_bytes: usize },
    TooManyArtifacts { count: usize, max: usize },
    TooManyWorkspaceEntries { max: usize },
    ArchiveTooLarge { max_bytes: usize },
    InvalidArchive(String),
    InvalidMetadata(String),
    Io { path: String, message: String },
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
            Self::TooManyWorkspaceEntries { max } => {
                write!(f, "artifact paths cover more than {max} workspace entries; narrow them")
            },
            Self::ArchiveTooLarge { max_bytes } => {
                write!(f, "step artifact archive exceeds {max_bytes}-byte uncompressed limit")
            },
            Self::InvalidArchive(message) => write!(f, "invalid step artifact archive: {message}"),
            Self::InvalidMetadata(message) => {
                write!(f, "invalid step artifact metadata: {message}")
            },
            Self::Io { path, message } => {
                write!(f, "step artifact I/O error at {path:?}: {message}")
            },
        }
    }
}

impl std::error::Error for StepArtifactError {}

fn io_error(path: &str, error: impl std::fmt::Display) -> StepArtifactError {
    StepArtifactError::Io { path: path.to_owned(), message: error.to_string() }
}

pub fn check_relative_path(raw: &str) -> Result<(), &'static str> {
    if raw.is_empty() || raw.len() > crate::config::MAX_ARTIFACT_PATH_LEN {
        return Err("path must be 1..=255 bytes");
    }
    if raw.starts_with('/') || raw.contains('\\') || raw.chars().any(char::is_control) {
        return Err("path must be a relative POSIX path without control characters");
    }
    for segment in raw.split('/') {
        if matches!(segment, "" | "." | "..") {
            return Err("path must not contain empty, '.', or '..' segments");
        }
        if segment.eq_ignore_ascii_case(".git") {
            return Err("path must not enter a .git directory");
        }
    }
    Ok(())
}

fn require_relative_path(raw: &str) -> Result<(), StepArtifactError> {
    check_relative_path(raw)
        .map_err(|reason| StepArtifactError::InvalidPath { path: raw.to_owned(), reason })
}

fn check_no_symlinks_under(
    root: &std::path::Path,
    relative: &str,
) -> Result<std::path::PathBuf, StepArtifactError> {
    require_relative_path(relative)?;
    let mut current = root.to_path_buf();
    for segment in relative.split('/') {
        current.push(segment);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(StepArtifactError::SymlinkRejected(relative.to_owned()));
            },
            Ok(_) => {},
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(io_error(relative, error)),
        }
    }
    Ok(current)
}

struct RuleGlobs {
    globs: Vec<String>,
    names_directory: bool,
}

fn resolve_rule_globs(
    workspace: &std::path::Path,
    patterns: &[crate::config::ArtifactPathPattern],
) -> Result<RuleGlobs, StepArtifactError> {
    let mut globs = Vec::with_capacity(patterns.len());
    let mut names_directory = false;
    for pattern in patterns {
        let pattern = pattern.as_str();
        if pattern.contains(['*', '?']) {
            globs.push(pattern.to_owned());
        } else {
            names_directory |= check_no_symlinks_under(workspace, pattern)?.is_dir();
            globs.push(format!("{pattern}/**"));
        }
    }
    assert_eq!(globs.len(), patterns.len());
    Ok(RuleGlobs { globs, names_directory })
}

fn walk_matching_files(
    workspace: &std::path::Path,
    globs: &[&str],
) -> Result<Vec<String>, StepArtifactError> {
    let mut files = Vec::new();
    let mut stack = vec![(workspace.to_path_buf(), String::new(), 0_usize)];
    let mut visited: usize = 0;
    while let Some((dir, prefix, depth)) = stack.pop() {
        for entry in std::fs::read_dir(&dir).map_err(|error| io_error(&prefix, error))? {
            let entry = entry.map_err(|error| io_error(&prefix, error))?;
            visited += 1;
            if visited > WALK_ENTRIES_MAX {
                return Err(StepArtifactError::TooManyWorkspaceEntries { max: WALK_ENTRIES_MAX });
            }
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            let relative =
                if prefix.is_empty() { name.to_string() } else { format!("{prefix}/{name}") };
            let file_type = entry.file_type().map_err(|error| io_error(&relative, error))?;
            let matches = if file_type.is_dir() {
                name != ".git"
                    && globs
                        .iter()
                        .any(|glob| crate::path_glob::directory_may_hold_match(glob, &relative))
            } else {
                file_type.is_file()
                    && globs.iter().any(|glob| crate::path_glob::matches(glob, &relative))
            };
            if !matches {
                continue;
            }
            if file_name.to_str().is_none() {
                return Err(StepArtifactError::InvalidPath {
                    path: relative,
                    reason: "path must be UTF-8",
                });
            }
            if file_type.is_dir() {
                if depth >= WALK_DEPTH_MAX {
                    return Err(StepArtifactError::InvalidPath {
                        path: relative,
                        reason: "path is nested too deeply",
                    });
                }
                stack.push((entry.path(), relative, depth + 1));
            } else {
                require_relative_path(&relative)?;
                files.push(relative);
            }
        }
    }
    files.sort();
    Ok(files)
}

pub fn plan_step_artifacts(
    workspace: &std::path::Path,
    rules: &[crate::config::ArtifactUploadSpec],
) -> Result<Vec<PlannedStepArtifact>, StepArtifactError> {
    let mut resolved = Vec::with_capacity(rules.len());
    for rule in rules {
        resolved.push((rule.name.as_ref(), resolve_rule_globs(workspace, &rule.paths)?));
    }
    let globs: Vec<&str> =
        resolved.iter().flat_map(|(_, rule)| rule.globs.iter().map(String::as_str)).collect();
    let files = walk_matching_files(workspace, &globs)?;

    let mut planned = Vec::new();
    let mut unnamed_paths = std::collections::BTreeSet::new();
    for (name, rule) in resolved {
        let mut matched = files
            .iter()
            .filter(|file| rule.globs.iter().any(|glob| crate::path_glob::matches(glob, file)))
            .cloned();
        let Some(name) = name else {
            unnamed_paths.extend(matched);
            continue;
        };
        let Some(first) = matched.next() else {
            continue;
        };
        let mut paths = vec![first];
        paths.extend(matched);
        planned.push(match <[String; 1]>::try_from(paths) {
            Ok([path]) if !rule.names_directory => {
                PlannedStepArtifact::File { name: Some(name.clone()), path }
            },
            Ok(paths) => PlannedStepArtifact::Archive { name: name.clone(), paths: paths.to_vec() },
            Err(paths) => PlannedStepArtifact::Archive { name: name.clone(), paths },
        });
    }
    planned.extend(
        unnamed_paths.into_iter().map(|path| PlannedStepArtifact::File { name: None, path }),
    );
    if planned.len() > ARTIFACTS_PER_JOB_MAX {
        return Err(StepArtifactError::TooManyArtifacts {
            count: planned.len(),
            max: ARTIFACTS_PER_JOB_MAX,
        });
    }
    Ok(planned)
}

pub fn prepare_step_artifact(
    workspace: &std::path::Path,
    step_name: &str,
    planned: PlannedStepArtifact,
) -> Result<PreparedStepArtifact, StepArtifactError> {
    let (artifact_name, content, payload) = match planned {
        PlannedStepArtifact::File { name, path } => {
            let file = read_regular_file(workspace, &path, ARTIFACT_PAYLOAD_BYTES_MAX)?;
            let content = StepArtifactContent::File { path, executable: file.executable };
            (name, content, file.bytes)
        },
        PlannedStepArtifact::Archive { name, paths } => {
            let payload = pack_tar_zst(workspace, &paths)?;
            if payload.len() > ARTIFACT_PAYLOAD_BYTES_MAX {
                return Err(StepArtifactError::PayloadTooLarge {
                    path: format!("{name}.tar.zst"),
                    bytes: payload.len(),
                    max_bytes: ARTIFACT_PAYLOAD_BYTES_MAX,
                });
            }
            (Some(name), StepArtifactContent::Archive { file_count: paths.len() }, payload)
        },
    };
    assert!(payload.len() <= ARTIFACT_PAYLOAD_BYTES_MAX);
    Ok(PreparedStepArtifact {
        sha256: sha2::Sha256::digest(&payload).into(),
        payload,
        metadata: StepArtifactMetadata {
            step: step_name.to_owned(),
            artifact_name: artifact_name.map(|name| name.as_str().to_owned()),
            content,
        },
    })
}

struct RegularFile {
    bytes: Vec<u8>,
    executable: bool,
}

fn read_regular_file(
    workspace: &std::path::Path,
    relative: &str,
    max_bytes: usize,
) -> Result<RegularFile, StepArtifactError> {
    let path = check_no_symlinks_under(workspace, relative)?;
    let flags = rustix::fs::OFlags::RDONLY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::NONBLOCK
        | rustix::fs::OFlags::CLOEXEC;
    let file = std::fs::File::from(
        rustix::fs::open(&path, flags, rustix::fs::Mode::empty())
            .map_err(|error| io_error(relative, error))?,
    );
    let meta = file.metadata().map_err(|error| io_error(relative, error))?;
    if !meta.is_file() {
        return Err(StepArtifactError::InvalidPath {
            path: relative.to_owned(),
            reason: "expected regular file",
        });
    }
    let too_large =
        |bytes| StepArtifactError::PayloadTooLarge { path: relative.to_owned(), bytes, max_bytes };
    let declared = usize::try_from(meta.len()).unwrap_or(usize::MAX);
    if declared > max_bytes {
        return Err(too_large(declared));
    }
    let cap = u64::try_from(max_bytes.saturating_add(1)).unwrap_or(u64::MAX);
    let mut bytes = Vec::with_capacity(declared);
    file.take(cap).read_to_end(&mut bytes).map_err(|error| io_error(relative, error))?;
    if bytes.len() > max_bytes {
        return Err(too_large(bytes.len()));
    }
    Ok(RegularFile { bytes, executable: meta.permissions().mode() & MODE_EXECUTE_BITS != 0 })
}

fn pack_tar_zst(
    workspace: &std::path::Path,
    paths: &[String],
) -> Result<Vec<u8>, StepArtifactError> {
    if paths.len() > ARCHIVE_ENTRIES_MAX {
        return Err(StepArtifactError::InvalidArchive(format!(
            "too many files in archive (maximum {ARCHIVE_ENTRIES_MAX})"
        )));
    }
    let too_large =
        || StepArtifactError::ArchiveTooLarge { max_bytes: ARCHIVE_UNCOMPRESSED_BYTES_MAX };
    let compress_error =
        |error: std::io::Error| StepArtifactError::InvalidArchive(format!("zstd: {error}"));
    let mut encoder =
        zstd::stream::write::Encoder::new(Vec::new(), ZSTD_LEVEL).map_err(compress_error)?;
    let mut remaining = ARCHIVE_UNCOMPRESSED_BYTES_MAX - TAR_TRAILER_SIZE;
    for path in paths {
        remaining = remaining.checked_sub(TAR_BLOCK_SIZE).ok_or_else(too_large)?;
        let file = read_regular_file(workspace, path, remaining).map_err(|error| match error {
            StepArtifactError::PayloadTooLarge { .. } => too_large(),
            other => other,
        })?;
        let padded = file.bytes.len().next_multiple_of(TAR_BLOCK_SIZE);
        remaining = remaining.checked_sub(padded).ok_or_else(too_large)?;
        encoder.write_all(&build_ustar_header(path, &file)?).map_err(compress_error)?;
        encoder.write_all(&file.bytes).map_err(compress_error)?;
        encoder
            .write_all(&[0_u8; TAR_BLOCK_SIZE][..padded - file.bytes.len()])
            .map_err(compress_error)?;
    }
    encoder.write_all(&[0_u8; TAR_TRAILER_SIZE]).map_err(compress_error)?;
    encoder.finish().map_err(compress_error)
}

fn decompress_tar(compressed: &[u8]) -> Result<Vec<u8>, StepArtifactError> {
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
    Ok(tar_bytes)
}

#[derive(Debug, PartialEq, Eq)]
struct ArchiveEntry<'a> {
    path: String,
    executable: bool,
    content: &'a [u8],
}

fn parse_tar(tar_bytes: &[u8]) -> Result<Vec<ArchiveEntry<'_>>, StepArtifactError> {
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
        let path = parse_ustar_path(header)?;
        require_relative_path(&path)?;
        let mode = parse_tar_octal(&header[100..108])?;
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
        entries.push(ArchiveEntry {
            path,
            executable: mode & 0o111 != 0,
            content: &tar_bytes[offset..end],
        });
        offset = end.next_multiple_of(TAR_BLOCK_SIZE);
    }
    Ok(entries)
}

fn build_ustar_header(
    path: &str,
    file: &RegularFile,
) -> Result<[u8; TAR_BLOCK_SIZE], StepArtifactError> {
    let (prefix, name) = split_ustar_path(path)?;
    let mode = if file.executable { MODE_EXECUTABLE } else { MODE_REGULAR };
    let mut header = [0_u8; TAR_BLOCK_SIZE];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    let size_octal = format!("{:011o}\0", file.bytes.len());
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

pub fn extract_downloaded_artifact(
    workspace: &std::path::Path,
    target_subdir: Option<&str>,
    content: &StepArtifactContent,
    payload: &[u8],
) -> Result<usize, StepArtifactError> {
    let dest_root = match target_subdir {
        Some(subdir) => create_dirs_safely(workspace, subdir)?,
        None => workspace.to_path_buf(),
    };
    match content {
        StepArtifactContent::File { path, executable } => {
            write_file_safely(&dest_root, path, *executable, payload)?;
            Ok(1)
        },
        StepArtifactContent::Archive { file_count } => {
            let tar_bytes = decompress_tar(payload)?;
            let entries = parse_tar(&tar_bytes)?;
            if entries.len() != *file_count {
                return Err(StepArtifactError::InvalidArchive(format!(
                    "archive holds {} files, expected {file_count}",
                    entries.len()
                )));
            }
            for entry in &entries {
                write_file_safely(&dest_root, &entry.path, entry.executable, entry.content)?;
            }
            Ok(entries.len())
        },
    }
}

fn create_dirs_safely(
    root: &std::path::Path,
    relative: &str,
) -> Result<std::path::PathBuf, StepArtifactError> {
    require_relative_path(relative)?;
    let mut current = root.to_path_buf();
    for segment in relative.split('/') {
        current.push(segment);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(StepArtifactError::SymlinkRejected(relative.to_owned()));
            },
            Ok(meta) if meta.file_type().is_dir() => {},
            Ok(_) => {
                return Err(StepArtifactError::InvalidPath {
                    path: relative.to_owned(),
                    reason: "path component exists and is not a directory",
                });
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&current).map_err(|error| io_error(relative, error))?;
            },
            Err(error) => return Err(io_error(relative, error)),
        }
    }
    Ok(current)
}

fn write_file_safely(
    root: &std::path::Path,
    relative: &str,
    executable: bool,
    content: &[u8],
) -> Result<(), StepArtifactError> {
    require_relative_path(relative)?;
    let target = match relative.rsplit_once('/') {
        Some((parent, file_name)) => create_dirs_safely(root, parent)?.join(file_name),
        None => root.join(relative),
    };
    let flags = rustix::fs::OFlags::WRONLY
        | rustix::fs::OFlags::CREATE
        | rustix::fs::OFlags::TRUNC
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC;
    let mode = if executable { MODE_EXECUTABLE } else { MODE_REGULAR };
    let mut file = match rustix::fs::open(&target, flags, rustix::fs::Mode::from_raw_mode(0o600)) {
        Ok(opened) => std::fs::File::from(opened),
        Err(rustix::io::Errno::LOOP) => {
            return Err(StepArtifactError::SymlinkRejected(relative.to_owned()));
        },
        Err(error) => return Err(io_error(relative, error)),
    };
    file.write_all(content).map_err(|error| io_error(relative, error))?;
    file.set_permissions(std::fs::Permissions::from_mode(mode))
        .map_err(|error| io_error(relative, error))
}

#[cfg(test)]
mod tests {
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("garimpo-art-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, relative: &str, content: &[u8]) {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    fn rule(name: Option<&str>, paths: &[&str]) -> crate::config::ArtifactUploadSpec {
        crate::config::ArtifactUploadSpec {
            name: name.map(|name| crate::config::ArtifactName::parse("build", name).unwrap()),
            paths: paths
                .iter()
                .map(|path| crate::config::ArtifactPathPattern::parse("build", path).unwrap())
                .collect(),
            when: crate::config::StepWhenStatus::OnSuccess,
        }
    }

    fn mode(path: &std::path::Path) -> u32 {
        use std::os::unix::fs::PermissionsExt as _;

        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn path_validation_rejects_traversal_absolute_and_git_paths() {
        for rejected in [
            "",
            "/etc/passwd",
            "../escape",
            "a/../b",
            "a//b",
            "a\\b",
            "a\u{7f}b",
            ".git/config",
            "sub/.GIT/hooks/post-checkout",
        ] {
            assert!(super::check_relative_path(rejected).is_err(), "{rejected:?}");
        }
        for accepted in ["dist/app.bin", ".github/workflow", "a/.gitignore", "with space"] {
            assert_eq!(super::check_relative_path(accepted), Ok(()), "{accepted:?}");
        }
    }

    #[test]
    fn named_directories_round_trip_through_an_archive_with_their_modes() {
        use std::os::unix::fs::PermissionsExt as _;

        let source = TempDir::new();
        source.write("out/a.txt", b"alpha");
        source.write("out/sub/app", &[7_u8; 1_000]);
        std::fs::set_permissions(
            source.0.join("out/sub/app"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();

        let planned =
            super::plan_step_artifacts(&source.0, &[rule(Some("bundle"), &["out"])]).unwrap();
        assert_eq!(planned.len(), 1);
        assert_eq!(
            planned[0].relative_path(2),
            "step-artifacts/attempt-2/named/bundle/bundle.tar.zst"
        );
        let prepared =
            super::prepare_step_artifact(&source.0, "build", planned[0].clone()).unwrap();
        let json = serde_json::to_string(&prepared.metadata).unwrap();
        let metadata = super::StepArtifactMetadata::parse(&json).unwrap();
        assert_eq!(metadata, prepared.metadata);
        assert_eq!(metadata.artifact_name.as_deref(), Some("bundle"));

        let dest = TempDir::new();
        let extracted = super::extract_downloaded_artifact(
            &dest.0,
            Some("imported"),
            &metadata.content,
            &prepared.payload,
        )
        .unwrap();
        assert_eq!(extracted, 2);
        assert_eq!(std::fs::read(dest.0.join("imported/out/a.txt")).unwrap(), b"alpha");
        assert_eq!(std::fs::read(dest.0.join("imported/out/sub/app")).unwrap(), [7_u8; 1_000]);
        assert_eq!(mode(&dest.0.join("imported/out/a.txt")), 0o644);
        assert_eq!(mode(&dest.0.join("imported/out/sub/app")), 0o755);
    }

    #[test]
    fn single_files_keep_their_path_and_mode() {
        use std::os::unix::fs::PermissionsExt as _;

        let source = TempDir::new();
        source.write("target/release/app", b"binary");
        std::fs::set_permissions(
            source.0.join("target/release/app"),
            std::fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        let mut planned =
            super::plan_step_artifacts(&source.0, &[rule(None, &["target/release/app"])]).unwrap();
        let planned = planned.pop().unwrap();
        assert_eq!(planned.relative_path(1), "step-artifacts/attempt-1/files/target/release/app");
        let prepared = super::prepare_step_artifact(&source.0, "build", planned).unwrap();
        let json = serde_json::to_value(&prepared.metadata).unwrap();
        assert_eq!(json["step"], "build");
        assert_eq!(json["path"], "target/release/app");

        let dest = TempDir::new();
        super::extract_downloaded_artifact(
            &dest.0,
            None,
            &prepared.metadata.content,
            &prepared.payload,
        )
        .unwrap();
        assert_eq!(std::fs::read(dest.0.join("target/release/app")).unwrap(), b"binary");
        assert_eq!(mode(&dest.0.join("target/release/app")), 0o755);
    }

    #[test]
    fn overlapping_rules_keep_every_name_and_never_share_a_stored_path() {
        let source = TempDir::new();
        source.write("report.xml", b"report");
        source.write("bundle.tar.zst", b"made by the step");
        source.write("logs/a.log", b"a");
        source.write("logs/b.log", b"b");
        let planned = super::plan_step_artifacts(
            &source.0,
            &[
                rule(Some("first"), &["report.xml"]),
                rule(Some("second"), &["report.xml"]),
                rule(Some("bundle"), &["logs/*.log"]),
                rule(None, &["*.xml", "bundle.tar.zst"]),
                rule(None, &["report.xml"]),
            ],
        )
        .unwrap();
        let stored: std::collections::BTreeSet<String> =
            planned.iter().map(|artifact| artifact.relative_path(1)).collect();
        assert_eq!(planned.len(), 5);
        assert_eq!(
            stored.into_iter().collect::<Vec<_>>(),
            [
                "step-artifacts/attempt-1/files/bundle.tar.zst",
                "step-artifacts/attempt-1/files/report.xml",
                "step-artifacts/attempt-1/named/bundle/bundle.tar.zst",
                "step-artifacts/attempt-1/named/first/report.xml",
                "step-artifacts/attempt-1/named/second/report.xml",
            ]
        );
    }

    #[test]
    fn walks_only_where_the_patterns_can_match() {
        let source = TempDir::new();
        source.write("dist/app", b"app");
        source.write(".git/config", b"config");
        std::os::unix::fs::symlink("/", source.0.join("root")).unwrap();
        let unreadable = source.0.join("node_modules");
        std::fs::write(&unreadable, b"").unwrap();
        assert_eq!(super::walk_matching_files(&source.0, &["dist/**"]).unwrap(), ["dist/app"]);
        assert_eq!(
            super::walk_matching_files(&source.0, &["**"]).unwrap(),
            ["dist/app", "node_modules"]
        );
    }

    #[test]
    fn rejects_more_artifacts_than_a_job_may_hold() {
        let source = TempDir::new();
        for index in 0..=super::ARTIFACTS_PER_JOB_MAX {
            source.write(&format!("logs/{index}.log"), b"log");
        }
        assert_eq!(
            super::plan_step_artifacts(&source.0, &[rule(None, &["logs"])]),
            Err(super::StepArtifactError::TooManyArtifacts {
                count: super::ARTIFACTS_PER_JOB_MAX + 1,
                max: super::ARTIFACTS_PER_JOB_MAX,
            })
        );
        let named = super::plan_step_artifacts(&source.0, &[rule(Some("logs"), &["logs"])]);
        assert_eq!(named.unwrap().len(), 1);
    }

    #[test]
    fn rejects_symlinks_when_reading_and_writing() {
        let source = TempDir::new();
        let outside = TempDir::new();
        outside.write("secret", b"secret");
        std::os::unix::fs::symlink(outside.0.join("secret"), source.0.join("leak.txt")).unwrap();
        std::os::unix::fs::symlink(&outside.0, source.0.join("linked")).unwrap();

        for path in ["leak.txt", "linked/secret"] {
            assert!(matches!(
                super::plan_step_artifacts(&source.0, &[rule(None, &[path])]),
                Err(super::StepArtifactError::SymlinkRejected(_))
            ));
            let content =
                super::StepArtifactContent::File { path: path.to_owned(), executable: false };
            assert!(matches!(
                super::extract_downloaded_artifact(&source.0, None, &content, b"overwritten"),
                Err(super::StepArtifactError::SymlinkRejected(_))
            ));
        }
        assert_eq!(std::fs::read(outside.0.join("secret")).unwrap(), b"secret");
    }

    #[test]
    fn an_archive_at_the_size_limit_can_be_unpacked_and_a_larger_one_is_not_packed() {
        let source = TempDir::new();
        let content_max =
            super::ARCHIVE_UNCOMPRESSED_BYTES_MAX - super::TAR_TRAILER_SIZE - super::TAR_BLOCK_SIZE;
        let file = std::fs::File::create(source.0.join("zeros")).unwrap();
        file.set_len(u64::try_from(content_max).unwrap()).unwrap();
        let packed = super::pack_tar_zst(&source.0, &["zeros".to_owned()]).unwrap();
        let tar_bytes = super::decompress_tar(&packed).unwrap();
        assert_eq!(tar_bytes.len(), super::ARCHIVE_UNCOMPRESSED_BYTES_MAX);
        assert_eq!(super::parse_tar(&tar_bytes).unwrap()[0].content.len(), content_max);

        file.set_len(u64::try_from(content_max + 1).unwrap()).unwrap();
        assert!(matches!(
            super::pack_tar_zst(&source.0, &["zeros".to_owned()]),
            Err(super::StepArtifactError::ArchiveTooLarge { .. })
        ));
    }
}
