use sha2::Digest as _;
use std::io::Read as _;
use std::io::Write as _;
use std::os::unix::fs::DirBuilderExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::fs::PermissionsExt as _;

pub const STEP_CACHE_MAX_MIB_DEFAULT: u64 = 10_240;
pub const STEP_CACHE_MAX_MIB_MIN: u64 = 1;
pub const STEP_CACHE_MAX_MIB_MAX: u64 = 1_048_576;
pub const STEP_CACHE_IDLE_TTL_SECS_DEFAULT: u64 = 7 * 86_400;
pub const STEP_CACHE_IDLE_TTL_SECS_MIN: u64 = 60;
pub const STEP_CACHE_IDLE_TTL_SECS_MAX: u64 = 365 * 86_400;
pub const CONTAINER_HOME_MOUNT_DIR: &str = "/run/garimpo-home";

const MIB: u64 = 1024 * 1024;
const HASH_FILES_MAX_FILES: usize = 1_024;
const HASH_FILES_WALK_ENTRIES_MAX: usize = 100_000;
const HASH_FILES_WALK_DEPTH_MAX: usize = 64;
const HASH_FILES_MAX_BYTES: u64 = 64 * 1024 * 1024;
const CACHE_ARCHIVE_ENTRIES_MAX: usize = 500_000;
const CACHE_WALK_DEPTH_MAX: usize = 64;
const CACHE_MAX_KEY_LEN: usize = 512;
const CACHE_MAX_PATH_LEN: usize = 4_096;
const CACHE_MAX_SEGMENT_LEN: usize = 255;
const TAR_BLOCK_SIZE: usize = 512;
const TAR_TRAILER_SIZE: usize = TAR_BLOCK_SIZE * 2;
const ZSTD_LEVEL: i32 = 3;
const MODE_REGULAR: u32 = 0o644;
const MODE_EXECUTABLE: u32 = 0o755;
const MODE_EXECUTE_BITS: u32 = 0o111;
const STREAM_BUF_SIZE: usize = 64 * 1024;
const LONG_LINK_NAME: &[u8] = b"././@LongLink";

const _: () = assert!(STEP_CACHE_MAX_MIB_MIN <= STEP_CACHE_MAX_MIB_DEFAULT);
const _: () = assert!(STEP_CACHE_MAX_MIB_DEFAULT <= STEP_CACHE_MAX_MIB_MAX);
const _: () = assert!(STEP_CACHE_IDLE_TTL_SECS_MIN <= STEP_CACHE_IDLE_TTL_SECS_DEFAULT);
const _: () = assert!(STEP_CACHE_IDLE_TTL_SECS_DEFAULT <= STEP_CACHE_IDLE_TTL_SECS_MAX);
const _: () = assert!(TAR_BLOCK_SIZE == 512);
const _: () = assert!(MODE_REGULAR & MODE_EXECUTE_BITS == 0);
const _: () = assert!(MODE_EXECUTABLE & MODE_EXECUTE_BITS == MODE_EXECUTE_BITS);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepCacheConfig {
    pub max_bytes: u64,
    pub idle_ttl: std::time::Duration,
}

impl Default for StepCacheConfig {
    fn default() -> Self {
        Self {
            max_bytes: STEP_CACHE_MAX_MIB_DEFAULT * MIB,
            idle_ttl: std::time::Duration::from_secs(STEP_CACHE_IDLE_TTL_SECS_DEFAULT),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepCacheError {
    InvalidPath { path: String, reason: &'static str },
    InvalidKey(&'static str),
    SymlinkRejected(String),
    HashFilesLimitExceeded(&'static str),
    ArchiveLimitExceeded(&'static str),
    InvalidArchive(String),
    Io { path: String, message: String },
}

impl std::fmt::Display for StepCacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPath { path, reason } => {
                write!(f, "unsafe cache path {path:?}: {reason}")
            },
            Self::InvalidKey(reason) => write!(f, "invalid cache key: {reason}"),
            Self::SymlinkRejected(path) => {
                write!(f, "refusing to follow symlink in cache path {path:?}")
            },
            Self::HashFilesLimitExceeded(reason) => {
                write!(f, "hash_files() exceeded limit: {reason}")
            },
            Self::ArchiveLimitExceeded(reason) => {
                write!(f, "cache archive exceeded limit: {reason}")
            },
            Self::InvalidArchive(message) => write!(f, "invalid cache archive: {message}"),
            Self::Io { path, message } => write!(f, "cache I/O error at {path:?}: {message}"),
        }
    }
}

impl std::error::Error for StepCacheError {}

fn io_error(path: &str, error: impl std::fmt::Display) -> StepCacheError {
    StepCacheError::Io { path: path.to_owned(), message: error.to_string() }
}

fn path_io_error(path: &std::path::Path, error: impl std::fmt::Display) -> StepCacheError {
    StepCacheError::Io { path: path.display().to_string(), message: error.to_string() }
}

#[expect(
    clippy::disallowed_methods,
    reason = "step cache access timestamps and TTL eviction live only on the local worker"
)]
#[must_use]
pub fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

pub fn container_home_mount_arg(home_dir: &std::path::Path) -> Result<String, String> {
    let rendered = home_dir.display().to_string();
    if rendered.contains(':') || rendered.contains('\0') {
        return Err(rendered);
    }
    Ok(format!("{rendered}:{CONTAINER_HOME_MOUNT_DIR}:rw"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheScope {
    project_id: i64,
    write_scope: String,
    read_scopes: Vec<String>,
}

impl CacheScope {
    #[must_use]
    pub fn from_run(
        project_id: i64,
        default_branch: &str,
        ref_name: &str,
        pr_number: Option<u32>,
        is_pull_request: bool,
    ) -> Self {
        let norm_default = normalize_branch(default_branch);
        let default_name = if norm_default.is_empty() { "main" } else { norm_default };
        let default_scope = format!("branch:{default_name}");
        let norm_ref = normalize_branch(ref_name);
        let is_pr = is_pull_request || pr_number.is_some();

        if !is_pr && norm_ref == default_name {
            return Self {
                project_id,
                write_scope: default_scope.clone(),
                read_scopes: vec![default_scope],
            };
        }

        let own_scope = if is_pr && (norm_ref.is_empty() || norm_ref == default_name) {
            format!("pr:{}", pr_number.unwrap_or(0))
        } else if norm_ref.is_empty() {
            "detached".to_owned()
        } else {
            format!("branch:{norm_ref}")
        };
        Self {
            project_id,
            write_scope: own_scope.clone(),
            read_scopes: vec![own_scope, default_scope],
        }
    }

    #[must_use]
    pub const fn project_id(&self) -> i64 {
        self.project_id
    }

    #[must_use]
    pub fn write_scope(&self) -> &str {
        &self.write_scope
    }

    #[must_use]
    pub fn read_scopes(&self) -> &[String] {
        &self.read_scopes
    }
}

fn normalize_branch(raw: &str) -> &str {
    let trimmed = raw.trim();
    trimmed.strip_prefix("refs/heads/").unwrap_or(trimmed)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluatedStepCache {
    pub spec: crate::config::StepCacheSpec,
    pub key: String,
    pub restore_keys: Vec<String>,
}

impl EvaluatedStepCache {
    pub fn evaluate(
        repo_dir: &std::path::Path,
        host_system: crate::NixSystem,
        spec: &crate::config::StepCacheSpec,
    ) -> Result<Self, StepCacheError> {
        let key = evaluate_key_template(repo_dir, host_system, &spec.key)?;
        let mut restore_keys = Vec::with_capacity(spec.restore_keys.len());
        for template in &spec.restore_keys {
            restore_keys.push(evaluate_key_template(repo_dir, host_system, template)?);
        }
        Ok(Self { spec: spec.clone(), key, restore_keys })
    }
}

pub fn evaluate_key_template(
    repo_dir: &std::path::Path,
    host_system: crate::NixSystem,
    template: &crate::config::CacheKeyTemplate,
) -> Result<String, StepCacheError> {
    let mut out = String::new();
    for segment in template.segments() {
        match segment {
            crate::config::CacheKeySegment::Literal(literal) => out.push_str(literal),
            crate::config::CacheKeySegment::Os => out.push_str(host_system.rust_os()),
            crate::config::CacheKeySegment::Arch => out.push_str(host_system.rust_arch()),
            crate::config::CacheKeySegment::HashFiles(patterns) => {
                out.push_str(&hash_files(repo_dir, patterns)?);
            },
        }
        if out.len() > CACHE_MAX_KEY_LEN {
            return Err(StepCacheError::InvalidKey("evaluated cache key exceeds 512 bytes"));
        }
    }
    if out.is_empty() {
        return Err(StepCacheError::InvalidKey("evaluated cache key must not be empty"));
    }
    if out.bytes().any(|byte| byte == 0 || byte.is_ascii_control()) {
        return Err(StepCacheError::InvalidKey("evaluated cache key contains control characters"));
    }
    Ok(out)
}

pub fn hash_files(
    repo_dir: &std::path::Path,
    patterns: &[String],
) -> Result<String, StepCacheError> {
    for pattern in patterns {
        if !pattern.contains(['*', '?']) {
            drop(check_no_symlinks_under(repo_dir, pattern)?);
        }
    }

    let mut matched = Vec::new();
    let mut stack = vec![(repo_dir.to_path_buf(), String::new(), 0_usize)];
    let mut visited: usize = 0;

    while let Some((dir, prefix, depth)) = stack.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|error| io_error(&prefix, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| io_error(&prefix, error))?;
            visited += 1;
            if visited > HASH_FILES_WALK_ENTRIES_MAX {
                return Err(StepCacheError::HashFilesLimitExceeded(
                    "repository walk exceeded 100000 entries",
                ));
            }
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            let relative =
                if prefix.is_empty() { name.to_string() } else { format!("{prefix}/{name}") };
            let file_type = entry.file_type().map_err(|error| io_error(&relative, error))?;

            if file_type.is_symlink() {
                let relevant = patterns.iter().any(|pattern| {
                    crate::path_glob::matches(pattern, &relative)
                        || crate::path_glob::directory_may_hold_match(pattern, &relative)
                });
                if relevant {
                    return Err(StepCacheError::SymlinkRejected(relative));
                }
                continue;
            }
            if file_type.is_dir() {
                if name.eq_ignore_ascii_case(".git") {
                    continue;
                }
                if patterns
                    .iter()
                    .any(|pattern| crate::path_glob::directory_may_hold_match(pattern, &relative))
                {
                    if depth >= HASH_FILES_WALK_DEPTH_MAX {
                        return Err(StepCacheError::HashFilesLimitExceeded(
                            "directory nesting exceeded 64 levels",
                        ));
                    }
                    stack.push((entry.path(), relative, depth + 1));
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            if !patterns.iter().any(|pattern| crate::path_glob::matches(pattern, &relative)) {
                continue;
            }
            if file_name.to_str().is_none() {
                return Err(StepCacheError::InvalidPath {
                    path: relative,
                    reason: "path must be UTF-8",
                });
            }
            check_cache_relative_path(&relative)?;
            if matched.len() >= HASH_FILES_MAX_FILES {
                return Err(StepCacheError::HashFilesLimitExceeded("matched more than 1024 files"));
            }
            matched.push(relative);
        }
    }

    matched.sort();
    let mut hasher = sha2::Sha256::new();
    let mut total_bytes: u64 = 0;
    let mut buffer = vec![0_u8; STREAM_BUF_SIZE];

    for relative in &matched {
        let full_path = check_no_symlinks_under(repo_dir, relative)?;
        let mut file = open_regular_file_readonly(&full_path, relative)?;
        let meta = file.metadata().map_err(|error| io_error(relative, error))?;
        if !meta.is_file() {
            return Err(StepCacheError::InvalidPath {
                path: relative.clone(),
                reason: "expected regular file",
            });
        }
        let path_len = u64::try_from(relative.len()).unwrap_or(u64::MAX);
        hasher.update(path_len.to_be_bytes());
        hasher.update(relative.as_bytes());
        hasher.update(meta.len().to_be_bytes());

        loop {
            let read = file.read(&mut buffer).map_err(|error| io_error(relative, error))?;
            if read == 0 {
                break;
            }
            total_bytes = total_bytes
                .checked_add(u64::try_from(read).unwrap_or(u64::MAX))
                .ok_or(StepCacheError::HashFilesLimitExceeded("total hashed bytes overflow"))?;
            if total_bytes > HASH_FILES_MAX_BYTES {
                return Err(StepCacheError::HashFilesLimitExceeded(
                    "total hashed bytes exceeded 64 MiB",
                ));
            }
            hasher.update(&buffer[..read]);
        }
    }

    Ok(encode_hex(&hasher.finalize()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreHitKind {
    Exact,
    Fallback,
    Miss,
}

impl RestoreHitKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Fallback => "fallback",
            Self::Miss => "miss",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreOutcome {
    pub hit: RestoreHitKind,
    pub matched_key: Option<String>,
    pub restored_bytes: u64,
    pub file_count: usize,
    pub matched_in_writable_scope: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved { key: String, compressed_bytes: u64, uncompressed_bytes: u64, file_count: usize },
    Skipped { key: String, reason: &'static str },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EvictionReport {
    pub evicted_entries: usize,
    pub evicted_bytes: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CacheEntryMeta {
    key: String,
    project_id: i64,
    scope: String,
    created_at_secs: u64,
    last_accessed_at_secs: u64,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    file_count: usize,
}

#[derive(Debug, Clone)]
pub struct StepCacheStore {
    root: std::path::PathBuf,
    config: StepCacheConfig,
}

impl StepCacheStore {
    #[must_use]
    pub fn new(root: std::path::PathBuf, config: StepCacheConfig) -> Self {
        Self { root, config }
    }

    #[must_use]
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    pub fn restore(
        &self,
        scope: &CacheScope,
        evaluated: &EvaluatedStepCache,
        workspace_dir: &std::path::Path,
        home_dir: &std::path::Path,
    ) -> Result<RestoreOutcome, StepCacheError> {
        self.restore_at(scope, evaluated, workspace_dir, home_dir, now_unix_secs())
    }

    pub fn restore_at(
        &self,
        scope: &CacheScope,
        evaluated: &EvaluatedStepCache,
        workspace_dir: &std::path::Path,
        home_dir: &std::path::Path,
        now_secs: u64,
    ) -> Result<RestoreOutcome, StepCacheError> {
        if !evaluated.spec.policy.allows_pull() {
            return Ok(RestoreOutcome {
                hit: RestoreHitKind::Miss,
                matched_key: None,
                restored_bytes: 0,
                file_count: 0,
                matched_in_writable_scope: false,
            });
        }

        let candidate = self.find_matching_entry(scope, evaluated, now_secs)?;
        let Some((matched_scope, entry_id, hit_kind)) = candidate else {
            return Ok(RestoreOutcome {
                hit: RestoreHitKind::Miss,
                matched_key: None,
                restored_bytes: 0,
                file_count: 0,
                matched_in_writable_scope: false,
            });
        };

        let scope_dir = self.scope_dir(scope.project_id(), &matched_scope);
        let lock_file = open_lock_file(&scope_dir, &entry_id)?;
        flock_shared(&lock_file, &scope_dir)?;

        let meta_path = scope_dir.join(format!("{entry_id}.meta.json"));
        let archive_path = scope_dir.join(format!("{entry_id}.tar.zst"));
        let Some(mut meta) = read_meta_if_present(&meta_path)? else {
            return Ok(RestoreOutcome {
                hit: RestoreHitKind::Miss,
                matched_key: None,
                restored_bytes: 0,
                file_count: 0,
                matched_in_writable_scope: false,
            });
        };
        if !archive_path.is_file() || self.is_expired(&meta, now_secs) {
            return Ok(RestoreOutcome {
                hit: RestoreHitKind::Miss,
                matched_key: None,
                restored_bytes: 0,
                file_count: 0,
                matched_in_writable_scope: false,
            });
        }

        let extracted =
            extract_cache_archive(&archive_path, workspace_dir, home_dir, self.config.max_bytes)?;
        let matched_key = meta.key.clone();
        drop(lock_file);

        let touch_lock = open_lock_file(&scope_dir, &entry_id)?;
        if rustix::fs::flock(&touch_lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)
            .is_ok()
            && meta_path.is_file()
        {
            meta.last_accessed_at_secs = meta.last_accessed_at_secs.max(now_secs);
            drop(write_meta_atomic(&scope_dir, &entry_id, &meta));
        }

        Ok(RestoreOutcome {
            hit: hit_kind,
            matched_key: Some(matched_key),
            restored_bytes: extracted.uncompressed_bytes,
            file_count: extracted.file_count,
            matched_in_writable_scope: matched_scope == scope.write_scope(),
        })
    }

    pub fn save(
        &self,
        scope: &CacheScope,
        evaluated: &EvaluatedStepCache,
        restore: &RestoreOutcome,
        workspace_dir: &std::path::Path,
        home_dir: &std::path::Path,
    ) -> Result<SaveOutcome, StepCacheError> {
        self.save_at(scope, evaluated, restore, workspace_dir, home_dir, now_unix_secs())
    }

    pub fn save_at(
        &self,
        scope: &CacheScope,
        evaluated: &EvaluatedStepCache,
        restore: &RestoreOutcome,
        workspace_dir: &std::path::Path,
        home_dir: &std::path::Path,
        now_secs: u64,
    ) -> Result<SaveOutcome, StepCacheError> {
        if !evaluated.spec.policy.allows_push() {
            return Ok(SaveOutcome::Skipped {
                key: evaluated.key.clone(),
                reason: "policy is pull-only",
            });
        }
        if evaluated.spec.policy == crate::config::CachePolicy::PullPush
            && restore.hit == RestoreHitKind::Exact
        {
            return Ok(SaveOutcome::Skipped {
                key: evaluated.key.clone(),
                reason: "exact cache hit already exists",
            });
        }

        let scope_dir = self.scope_dir(scope.project_id(), scope.write_scope());
        ensure_private_dir(&scope_dir)?;

        let entry_id = sha256_hex(evaluated.key.as_bytes());
        let lock_file = open_lock_file(&scope_dir, &entry_id)?;
        flock_exclusive(&lock_file, &scope_dir)?;

        let meta_path = scope_dir.join(format!("{entry_id}.meta.json"));
        let archive_path = scope_dir.join(format!("{entry_id}.tar.zst"));
        if evaluated.spec.policy != crate::config::CachePolicy::Push
            && let Some(existing) = read_meta_if_present(&meta_path)?
            && existing.key == evaluated.key
            && archive_path.is_file()
            && !self.is_expired(&existing, now_secs)
        {
            return Ok(SaveOutcome::Skipped {
                key: evaluated.key.clone(),
                reason: "immutable cache entry already exists in writable scope",
            });
        }

        let files = collect_cache_files(&evaluated.spec.paths, workspace_dir, home_dir)?;
        if files.is_empty() {
            return Ok(SaveOutcome::Skipped {
                key: evaluated.key.clone(),
                reason: "no files matched cache paths",
            });
        }

        let temp_archive = temp_file_path(&scope_dir, &entry_id, "tar.zst.tmp");
        let packed = pack_cache_archive(&temp_archive, &files, workspace_dir, home_dir);
        let packed = match packed {
            Ok(stats) => stats,
            Err(error) => {
                drop(std::fs::remove_file(&temp_archive));
                return Err(error);
            },
        };

        if packed.compressed_bytes > self.config.max_bytes {
            drop(std::fs::remove_file(&temp_archive));
            return Ok(SaveOutcome::Skipped {
                key: evaluated.key.clone(),
                reason: "cache archive exceeds worker cache quota",
            });
        }

        std::fs::rename(&temp_archive, &archive_path)
            .map_err(|error| path_io_error(&archive_path, error))?;
        let meta = CacheEntryMeta {
            key: evaluated.key.clone(),
            project_id: scope.project_id(),
            scope: scope.write_scope().to_owned(),
            created_at_secs: now_secs,
            last_accessed_at_secs: now_secs,
            compressed_bytes: packed.compressed_bytes,
            uncompressed_bytes: packed.uncompressed_bytes,
            file_count: packed.file_count,
        };
        write_meta_atomic(&scope_dir, &entry_id, &meta)?;
        drop(lock_file);

        drop(self.evict_at(now_secs));

        Ok(SaveOutcome::Saved {
            key: evaluated.key.clone(),
            compressed_bytes: packed.compressed_bytes,
            uncompressed_bytes: packed.uncompressed_bytes,
            file_count: packed.file_count,
        })
    }

    pub fn evict_at(&self, now_secs: u64) -> Result<EvictionReport, StepCacheError> {
        if !self.root.is_dir() {
            return Ok(EvictionReport::default());
        }
        let evict_lock_path = self.root.join(".evict.lock");
        let evict_lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&evict_lock_path)
            .map_err(|error| path_io_error(&evict_lock_path, error))?;
        if rustix::fs::flock(&evict_lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)
            .is_err()
        {
            return Ok(EvictionReport::default());
        }

        let mut records = self.scan_all_entries()?;
        let mut report = EvictionReport::default();
        let mut kept = Vec::with_capacity(records.len());

        for record in records.drain(..) {
            if self.is_expired(&record.meta, now_secs) {
                if try_remove_entry(&record) {
                    report.evicted_entries += 1;
                    report.evicted_bytes = report.evicted_bytes.saturating_add(record.disk_bytes);
                } else {
                    kept.push(record);
                }
            } else {
                kept.push(record);
            }
        }

        let mut total_bytes: u64 = kept.iter().map(|record| record.disk_bytes).sum();
        if total_bytes > self.config.max_bytes {
            kept.sort_by_key(|record| {
                (record.meta.last_accessed_at_secs, record.meta.created_at_secs)
            });
            for record in kept {
                if total_bytes <= self.config.max_bytes {
                    break;
                }
                if try_remove_entry(&record) {
                    total_bytes = total_bytes.saturating_sub(record.disk_bytes);
                    report.evicted_entries += 1;
                    report.evicted_bytes = report.evicted_bytes.saturating_add(record.disk_bytes);
                }
            }
        }

        Ok(report)
    }

    fn is_expired(&self, meta: &CacheEntryMeta, now_secs: u64) -> bool {
        now_secs.saturating_sub(meta.last_accessed_at_secs) > self.config.idle_ttl.as_secs()
    }

    fn scope_dir(&self, project_id: i64, scope: &str) -> std::path::PathBuf {
        let scope_hash = sha256_hex(scope.as_bytes());
        self.root.join(format!("project-{project_id}")).join(format!("scope-{}", &scope_hash[..32]))
    }

    fn find_matching_entry(
        &self,
        scope: &CacheScope,
        evaluated: &EvaluatedStepCache,
        now_secs: u64,
    ) -> Result<Option<(String, String, RestoreHitKind)>, StepCacheError> {
        let exact_id = sha256_hex(evaluated.key.as_bytes());
        for candidate_scope in scope.read_scopes() {
            let scope_dir = self.scope_dir(scope.project_id(), candidate_scope);
            let meta_path = scope_dir.join(format!("{exact_id}.meta.json"));
            let archive_path = scope_dir.join(format!("{exact_id}.tar.zst"));
            if archive_path.is_file()
                && let Some(meta) = read_meta_if_present(&meta_path)?
                && meta.key == evaluated.key
                && !self.is_expired(&meta, now_secs)
            {
                return Ok(Some((candidate_scope.clone(), exact_id, RestoreHitKind::Exact)));
            }
        }

        for prefix in &evaluated.restore_keys {
            for candidate_scope in scope.read_scopes() {
                let scope_dir = self.scope_dir(scope.project_id(), candidate_scope);
                if let Some(entry_id) =
                    self.find_newest_prefix_match(&scope_dir, prefix, now_secs)?
                {
                    return Ok(Some((candidate_scope.clone(), entry_id, RestoreHitKind::Fallback)));
                }
            }
        }
        Ok(None)
    }

    fn find_newest_prefix_match(
        &self,
        scope_dir: &std::path::Path,
        prefix: &str,
        now_secs: u64,
    ) -> Result<Option<String>, StepCacheError> {
        let entries = match std::fs::read_dir(scope_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(path_io_error(scope_dir, error)),
        };

        let mut best: Option<(u64, u64, String)> = None;
        for entry in entries {
            let entry = entry.map_err(|error| path_io_error(scope_dir, error))?;
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            let Some(entry_id) = name.strip_suffix(".meta.json") else {
                continue;
            };
            let archive_path = scope_dir.join(format!("{entry_id}.tar.zst"));
            if !archive_path.is_file() {
                continue;
            }
            let Some(meta) = read_meta_if_present(&entry.path())? else {
                continue;
            };
            if !meta.key.starts_with(prefix) || self.is_expired(&meta, now_secs) {
                continue;
            }
            let rank = (meta.created_at_secs, meta.last_accessed_at_secs);
            let is_newer = best.as_ref().is_none_or(|(best_created, best_accessed, best_id)| {
                rank > (*best_created, *best_accessed)
                    || (rank == (*best_created, *best_accessed) && entry_id > best_id.as_str())
            });
            if is_newer {
                best =
                    Some((meta.created_at_secs, meta.last_accessed_at_secs, entry_id.to_owned()));
            }
        }
        Ok(best.map(|(_, _, entry_id)| entry_id))
    }

    fn scan_all_entries(&self) -> Result<Vec<StoredEntryRecord>, StepCacheError> {
        let mut records = Vec::new();
        let projects = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(records),
            Err(error) => return Err(path_io_error(&self.root, error)),
        };
        for project_entry in projects {
            let project_entry = project_entry.map_err(|error| path_io_error(&self.root, error))?;
            if !project_entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                continue;
            }
            let Ok(scopes) = std::fs::read_dir(project_entry.path()) else {
                continue;
            };
            for scope_entry in scopes {
                let Ok(scope_entry) = scope_entry else {
                    continue;
                };
                if !scope_entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                    continue;
                }
                let scope_dir = scope_entry.path();
                let Ok(files) = std::fs::read_dir(&scope_dir) else {
                    continue;
                };
                for file in files {
                    let Ok(file) = file else {
                        continue;
                    };
                    let file_name = file.file_name();
                    let Some(name) = file_name.to_str() else {
                        continue;
                    };
                    let Some(entry_id) = name.strip_suffix(".meta.json") else {
                        continue;
                    };
                    let Ok(Some(meta)) = read_meta_if_present(&file.path()) else {
                        continue;
                    };
                    let archive_path = scope_dir.join(format!("{entry_id}.tar.zst"));
                    let disk_bytes =
                        std::fs::metadata(&archive_path).map_or(meta.compressed_bytes, |m| m.len());
                    records.push(StoredEntryRecord {
                        scope_dir: scope_dir.clone(),
                        entry_id: entry_id.to_owned(),
                        meta,
                        disk_bytes,
                    });
                }
            }
        }
        Ok(records)
    }
}

struct StoredEntryRecord {
    scope_dir: std::path::PathBuf,
    entry_id: String,
    meta: CacheEntryMeta,
    disk_bytes: u64,
}

fn try_remove_entry(record: &StoredEntryRecord) -> bool {
    let Ok(lock_file) = open_lock_file(&record.scope_dir, &record.entry_id) else {
        return false;
    };
    if rustix::fs::flock(&lock_file, rustix::fs::FlockOperation::NonBlockingLockExclusive).is_err()
    {
        return false;
    }
    let archive_path = record.scope_dir.join(format!("{}.tar.zst", record.entry_id));
    let meta_path = record.scope_dir.join(format!("{}.meta.json", record.entry_id));
    let archive_removed = remove_if_exists(&archive_path);
    let meta_removed = remove_if_exists(&meta_path);
    drop(lock_file);
    archive_removed || meta_removed
}

fn remove_if_exists(path: &std::path::Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => false,
    }
}

fn ensure_private_dir(path: &std::path::Path) -> Result<(), StepCacheError> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|error| path_io_error(path, error))
}

fn open_lock_file(
    scope_dir: &std::path::Path,
    entry_id: &str,
) -> Result<std::fs::File, StepCacheError> {
    let lock_path = scope_dir.join(format!("{entry_id}.lock"));
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&lock_path)
        .map_err(|error| path_io_error(&lock_path, error))
}

fn flock_shared(file: &std::fs::File, dir: &std::path::Path) -> Result<(), StepCacheError> {
    rustix::fs::flock(file, rustix::fs::FlockOperation::LockShared)
        .map_err(|error| path_io_error(dir, error))
}

fn flock_exclusive(file: &std::fs::File, dir: &std::path::Path) -> Result<(), StepCacheError> {
    rustix::fs::flock(file, rustix::fs::FlockOperation::LockExclusive)
        .map_err(|error| path_io_error(dir, error))
}

fn read_meta_if_present(path: &std::path::Path) -> Result<Option<CacheEntryMeta>, StepCacheError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(path_io_error(path, error)),
    };
    let parsed = serde_json::from_slice(&bytes).ok();
    Ok(parsed)
}

fn write_meta_atomic(
    scope_dir: &std::path::Path,
    entry_id: &str,
    meta: &CacheEntryMeta,
) -> Result<(), StepCacheError> {
    let payload = serde_json::to_vec(meta)
        .map_err(|error| StepCacheError::InvalidArchive(format!("meta serialize: {error}")))?;
    let temp_path = temp_file_path(scope_dir, entry_id, "meta.json.tmp");
    let final_path = scope_dir.join(format!("{entry_id}.meta.json"));
    let write_res = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp_path)?;
        file.write_all(&payload)?;
        file.flush()
    })();
    if let Err(error) = write_res {
        drop(std::fs::remove_file(&temp_path));
        return Err(path_io_error(&temp_path, error));
    }
    std::fs::rename(&temp_path, &final_path).map_err(|error| {
        drop(std::fs::remove_file(&temp_path));
        path_io_error(&final_path, error)
    })
}

fn temp_file_path(scope_dir: &std::path::Path, entry_id: &str, suffix: &str) -> std::path::PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pid = std::process::id();
    scope_dir.join(format!(".{entry_id}.{pid}.{seq}.{suffix}"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = sha2::Sha256::digest(bytes);
    encode_hex(&digest)
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn check_cache_relative_path(raw: &str) -> Result<(), StepCacheError> {
    let invalid = |reason| StepCacheError::InvalidPath { path: raw.to_owned(), reason };
    if raw.is_empty() || raw.len() > CACHE_MAX_PATH_LEN {
        return Err(invalid("path must be 1..=4096 bytes"));
    }
    if raw.starts_with('/') || raw.contains('\\') || raw.chars().any(char::is_control) {
        return Err(invalid("path must be a relative POSIX path without control characters"));
    }
    for segment in raw.split('/') {
        if segment.len() > CACHE_MAX_SEGMENT_LEN {
            return Err(invalid("path segment exceeds 255 bytes"));
        }
        if matches!(segment, "" | "." | "..") {
            return Err(invalid("path must not contain empty, '.', or '..' segments"));
        }
        if segment.eq_ignore_ascii_case(".git") {
            return Err(invalid("path must not enter a .git directory"));
        }
    }
    Ok(())
}

fn check_no_symlinks_under(
    root: &std::path::Path,
    relative: &str,
) -> Result<std::path::PathBuf, StepCacheError> {
    check_cache_relative_path(relative)?;
    let mut current = root.to_path_buf();
    for segment in relative.split('/') {
        current.push(segment);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(StepCacheError::SymlinkRejected(relative.to_owned()));
            },
            Ok(_) => {},
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(io_error(relative, error)),
        }
    }
    Ok(current)
}

fn open_regular_file_readonly(
    full_path: &std::path::Path,
    relative: &str,
) -> Result<std::fs::File, StepCacheError> {
    let flags = rustix::fs::OFlags::RDONLY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::NONBLOCK
        | rustix::fs::OFlags::CLOEXEC;
    match rustix::fs::open(full_path, flags, rustix::fs::Mode::empty()) {
        Ok(fd) => Ok(std::fs::File::from(fd)),
        Err(rustix::io::Errno::LOOP) => Err(StepCacheError::SymlinkRejected(relative.to_owned())),
        Err(error) => Err(io_error(relative, error)),
    }
}

fn collect_cache_files(
    paths: &[crate::config::CachePath],
    workspace_dir: &std::path::Path,
    home_dir: &std::path::Path,
) -> Result<Vec<(crate::config::CachePathRoot, String)>, StepCacheError> {
    let mut collected = std::collections::BTreeSet::new();

    for cache_path in paths {
        let root_dir = match cache_path.root() {
            crate::config::CachePathRoot::Workspace => workspace_dir,
            crate::config::CachePathRoot::Home => home_dir,
        };
        let target = check_no_symlinks_under(root_dir, cache_path.relative())?;
        let meta = match std::fs::symlink_metadata(&target) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(io_error(cache_path.relative(), error)),
        };
        if meta.file_type().is_symlink() {
            return Err(StepCacheError::SymlinkRejected(cache_path.relative().to_owned()));
        }
        if meta.file_type().is_file() {
            collected.insert((cache_path.root(), cache_path.relative().to_owned()));
            continue;
        }
        if !meta.file_type().is_dir() {
            continue;
        }

        let mut stack = vec![(target, cache_path.relative().to_owned(), 0_usize)];
        while let Some((dir, prefix, depth)) = stack.pop() {
            let entries = std::fs::read_dir(&dir).map_err(|error| io_error(&prefix, error))?;
            for entry in entries {
                let entry = entry.map_err(|error| io_error(&prefix, error))?;
                let file_name = entry.file_name();
                let Some(name) = file_name.to_str() else {
                    continue;
                };
                if name.eq_ignore_ascii_case(".git") {
                    continue;
                }
                let relative = format!("{prefix}/{name}");
                let file_type = entry.file_type().map_err(|error| io_error(&relative, error))?;
                if file_type.is_symlink() {
                    continue;
                }
                if file_type.is_dir() {
                    if depth >= CACHE_WALK_DEPTH_MAX {
                        return Err(StepCacheError::ArchiveLimitExceeded(
                            "cache directory nesting exceeded 64 levels",
                        ));
                    }
                    stack.push((entry.path(), relative, depth + 1));
                } else if file_type.is_file() {
                    check_cache_relative_path(&relative)?;
                    if collected.len() >= CACHE_ARCHIVE_ENTRIES_MAX {
                        return Err(StepCacheError::ArchiveLimitExceeded(
                            "cache entry exceeds 500000 files",
                        ));
                    }
                    collected.insert((cache_path.root(), relative));
                }
            }
        }
    }

    Ok(collected.into_iter().collect())
}

struct ArchiveStats {
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    file_count: usize,
}

fn pack_cache_archive(
    dest_path: &std::path::Path,
    files: &[(crate::config::CachePathRoot, String)],
    workspace_dir: &std::path::Path,
    home_dir: &std::path::Path,
) -> Result<ArchiveStats, StepCacheError> {
    let dest_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dest_path)
        .map_err(|error| path_io_error(dest_path, error))?;
    let writer = std::io::BufWriter::with_capacity(STREAM_BUF_SIZE, dest_file);
    let compress_error =
        |error: std::io::Error| StepCacheError::InvalidArchive(format!("zstd: {error}"));
    let mut encoder =
        zstd::stream::write::Encoder::new(writer, ZSTD_LEVEL).map_err(compress_error)?;
    let mut copy_buf = vec![0_u8; STREAM_BUF_SIZE];
    let mut uncompressed_bytes: u64 = 0;
    let mut file_count: usize = 0;

    for (root_kind, relative) in files {
        let (root_dir, prefix_char) = match root_kind {
            crate::config::CachePathRoot::Workspace => (workspace_dir, "w"),
            crate::config::CachePathRoot::Home => (home_dir, "h"),
        };
        let full_path = check_no_symlinks_under(root_dir, relative)?;
        let mut src = match open_regular_file_readonly(&full_path, relative) {
            Ok(file) => file,
            Err(StepCacheError::Io { .. }) if !full_path.exists() => continue,
            Err(error) => return Err(error),
        };
        let meta = src.metadata().map_err(|error| io_error(relative, error))?;
        if !meta.is_file() {
            continue;
        }
        let size = meta.len();
        let executable = meta.permissions().mode() & MODE_EXECUTE_BITS != 0;
        let archive_path = format!("{prefix_char}/{relative}");

        write_tar_entry_headers(&mut encoder, &archive_path, size, executable)?;

        let mut remaining = size;
        while remaining > 0 {
            let chunk_cap =
                usize::try_from(remaining.min(u64::try_from(copy_buf.len()).unwrap_or(u64::MAX)))
                    .unwrap_or(copy_buf.len());
            let read =
                src.read(&mut copy_buf[..chunk_cap]).map_err(|error| io_error(relative, error))?;
            if read == 0 {
                return Err(io_error(relative, "file truncated while archiving"));
            }
            encoder.write_all(&copy_buf[..read]).map_err(compress_error)?;
            remaining -= u64::try_from(read).unwrap_or(u64::MAX);
        }
        let rem = usize::try_from(size % u64::try_from(TAR_BLOCK_SIZE).unwrap_or(512)).unwrap_or(0);
        if rem != 0 {
            let pad = TAR_BLOCK_SIZE - rem;
            encoder.write_all(&[0_u8; TAR_BLOCK_SIZE][..pad]).map_err(compress_error)?;
        }
        uncompressed_bytes = uncompressed_bytes.saturating_add(size);
        file_count += 1;
    }

    encoder.write_all(&[0_u8; TAR_TRAILER_SIZE]).map_err(compress_error)?;
    let mut writer = encoder.finish().map_err(compress_error)?;
    writer.flush().map_err(|error| path_io_error(dest_path, error))?;
    let dest_file = writer.into_inner().map_err(|error| path_io_error(dest_path, error))?;
    let compressed_bytes =
        dest_file.metadata().map_err(|error| path_io_error(dest_path, error))?.len();
    drop(dest_file);

    Ok(ArchiveStats { compressed_bytes, uncompressed_bytes, file_count })
}

#[derive(Debug)]
struct ExtractedStats {
    uncompressed_bytes: u64,
    file_count: usize,
}

fn extract_cache_archive(
    archive_path: &std::path::Path,
    workspace_dir: &std::path::Path,
    home_dir: &std::path::Path,
    max_compressed_bytes: u64,
) -> Result<ExtractedStats, StepCacheError> {
    let file =
        std::fs::File::open(archive_path).map_err(|error| path_io_error(archive_path, error))?;
    let reader = std::io::BufReader::with_capacity(STREAM_BUF_SIZE, file);
    let mut decoder = zstd::stream::read::Decoder::new(reader)
        .map_err(|error| StepCacheError::InvalidArchive(format!("zstd init: {error}")))?;

    let max_uncompressed = max_compressed_bytes.saturating_mul(16).max(1024 * 1024 * 1024);
    let mut header = [0_u8; TAR_BLOCK_SIZE];
    let mut copy_buf = vec![0_u8; STREAM_BUF_SIZE];
    let mut pending_long_name: Option<String> = None;
    let mut uncompressed_bytes: u64 = 0;
    let mut file_count: usize = 0;

    loop {
        if !read_exact_or_eof(&mut decoder, &mut header)? {
            break;
        }
        if header.iter().all(|&byte| byte == 0) {
            break;
        }
        verify_ustar_checksum(&header)?;
        let typeflag = header[156];
        let size = parse_tar_octal(&header[124..136])?;

        if typeflag == b'L' {
            if size == 0 || size > u64::try_from(CACHE_MAX_PATH_LEN + 16).unwrap_or(u64::MAX) {
                return Err(StepCacheError::InvalidArchive(
                    "invalid GNU long path entry length".to_owned(),
                ));
            }
            let size_usize = usize::try_from(size).map_err(|_| {
                StepCacheError::InvalidArchive("GNU long path length overflow".to_owned())
            })?;
            let mut raw_name = vec![0_u8; size_usize];
            decoder.read_exact(&mut raw_name).map_err(|error| {
                StepCacheError::InvalidArchive(format!("truncated long name: {error}"))
            })?;
            skip_tar_padding(&mut decoder, size)?;
            let trimmed_len = raw_name.iter().rposition(|&b| b != 0).map_or(0, |idx| idx + 1);
            raw_name.truncate(trimmed_len);
            let name = String::from_utf8(raw_name).map_err(|_| {
                StepCacheError::InvalidArchive("non-UTF-8 GNU long path".to_owned())
            })?;
            pending_long_name = Some(name);
            continue;
        }

        if typeflag != b'0' && typeflag != 0 {
            return Err(StepCacheError::InvalidArchive(format!(
                "unsupported tar entry type {typeflag:#x}; only regular files are allowed"
            )));
        }

        if file_count >= CACHE_ARCHIVE_ENTRIES_MAX {
            return Err(StepCacheError::ArchiveLimitExceeded("archive exceeds 500000 entries"));
        }
        uncompressed_bytes = uncompressed_bytes
            .checked_add(size)
            .ok_or(StepCacheError::ArchiveLimitExceeded("archive uncompressed size overflow"))?;
        if uncompressed_bytes > max_uncompressed {
            return Err(StepCacheError::ArchiveLimitExceeded(
                "archive uncompressed size exceeds safety limit",
            ));
        }

        let archive_path_str = match pending_long_name.take() {
            Some(long_name) => long_name,
            None => parse_ustar_path(&header)?,
        };
        let (dest_root, relative) = if let Some(rel) = archive_path_str.strip_prefix("w/") {
            (workspace_dir, rel)
        } else if let Some(rel) = archive_path_str.strip_prefix("h/") {
            (home_dir, rel)
        } else {
            return Err(StepCacheError::InvalidPath {
                path: archive_path_str,
                reason: "archive entry must start with w/ or h/",
            });
        };
        check_cache_relative_path(relative)?;
        let mode = parse_tar_octal(&header[100..108])?;
        let executable = mode & u64::from(MODE_EXECUTE_BITS) != 0;

        let mut out_file = create_file_safely(dest_root, relative)?;
        let mut remaining = size;
        while remaining > 0 {
            let chunk_cap =
                usize::try_from(remaining.min(u64::try_from(copy_buf.len()).unwrap_or(u64::MAX)))
                    .unwrap_or(copy_buf.len());
            decoder.read_exact(&mut copy_buf[..chunk_cap]).map_err(|error| {
                StepCacheError::InvalidArchive(format!("truncated tar entry: {error}"))
            })?;
            out_file
                .write_all(&copy_buf[..chunk_cap])
                .map_err(|error| io_error(relative, error))?;
            remaining -= u64::try_from(chunk_cap).unwrap_or(u64::MAX);
        }
        let target_mode = if executable { MODE_EXECUTABLE } else { MODE_REGULAR };
        out_file
            .set_permissions(std::fs::Permissions::from_mode(target_mode))
            .map_err(|error| io_error(relative, error))?;
        drop(out_file);

        skip_tar_padding(&mut decoder, size)?;
        file_count += 1;
    }

    Ok(ExtractedStats { uncompressed_bytes, file_count })
}

fn read_exact_or_eof(
    reader: &mut impl std::io::Read,
    buf: &mut [u8],
) -> Result<bool, StepCacheError> {
    let mut filled = 0;
    while filled < buf.len() {
        let read = reader
            .read(&mut buf[filled..])
            .map_err(|error| StepCacheError::InvalidArchive(format!("read tar header: {error}")))?;
        if read == 0 {
            if filled == 0 {
                return Ok(false);
            }
            return Err(StepCacheError::InvalidArchive("truncated tar header".to_owned()));
        }
        filled += read;
    }
    Ok(true)
}

fn skip_tar_padding(reader: &mut impl std::io::Read, size: u64) -> Result<(), StepCacheError> {
    let rem = usize::try_from(size % u64::try_from(TAR_BLOCK_SIZE).unwrap_or(512)).unwrap_or(0);
    if rem == 0 {
        return Ok(());
    }
    let pad = TAR_BLOCK_SIZE - rem;
    let mut discard = [0_u8; TAR_BLOCK_SIZE];
    reader
        .read_exact(&mut discard[..pad])
        .map_err(|error| StepCacheError::InvalidArchive(format!("truncated tar padding: {error}")))
}

fn create_dirs_safely(
    root: &std::path::Path,
    relative: &str,
) -> Result<std::path::PathBuf, StepCacheError> {
    check_cache_relative_path(relative)?;
    let mut current = root.to_path_buf();
    for segment in relative.split('/') {
        current.push(segment);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(StepCacheError::SymlinkRejected(relative.to_owned()));
            },
            Ok(meta) if meta.file_type().is_dir() => {},
            Ok(_) => {
                return Err(StepCacheError::InvalidPath {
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

fn create_file_safely(
    root: &std::path::Path,
    relative: &str,
) -> Result<std::fs::File, StepCacheError> {
    check_cache_relative_path(relative)?;
    let target = match relative.rsplit_once('/') {
        Some((parent, file_name)) => create_dirs_safely(root, parent)?.join(file_name),
        None => root.join(relative),
    };
    let flags = rustix::fs::OFlags::WRONLY
        | rustix::fs::OFlags::CREATE
        | rustix::fs::OFlags::TRUNC
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC;
    match rustix::fs::open(&target, flags, rustix::fs::Mode::from_raw_mode(0o600)) {
        Ok(fd) => Ok(std::fs::File::from(fd)),
        Err(rustix::io::Errno::LOOP) => Err(StepCacheError::SymlinkRejected(relative.to_owned())),
        Err(error) => Err(io_error(relative, error)),
    }
}

fn write_tar_entry_headers(
    writer: &mut impl std::io::Write,
    archive_path: &str,
    size: u64,
    executable: bool,
) -> Result<(), StepCacheError> {
    let write_err =
        |error: std::io::Error| StepCacheError::InvalidArchive(format!("tar write: {error}"));
    if let Some((prefix, name)) = split_ustar_path(archive_path) {
        let header = build_ustar_header(prefix, name, size, executable, b'0')?;
        writer.write_all(&header).map_err(write_err)?;
        return Ok(());
    }

    let mut long_payload = archive_path.as_bytes().to_vec();
    long_payload.push(0);
    let long_size = u64::try_from(long_payload.len()).unwrap_or(u64::MAX);
    let long_name_str = std::str::from_utf8(LONG_LINK_NAME)
        .unwrap_or_else(|_| unreachable!("LONG_LINK_NAME is ASCII"));
    let long_header = build_ustar_header("", long_name_str, long_size, false, b'L')?;
    writer.write_all(&long_header).map_err(write_err)?;
    writer.write_all(&long_payload).map_err(write_err)?;
    let rem = long_payload.len() % TAR_BLOCK_SIZE;
    if rem != 0 {
        writer.write_all(&[0_u8; TAR_BLOCK_SIZE][..TAR_BLOCK_SIZE - rem]).map_err(write_err)?;
    }

    let truncated = truncate_utf8_bytes(archive_path, 100);
    let header = build_ustar_header("", truncated, size, executable, b'0')?;
    writer.write_all(&header).map_err(write_err)
}

fn truncate_utf8_bytes(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn build_ustar_header(
    prefix: &str,
    name: &str,
    size: u64,
    executable: bool,
    typeflag: u8,
) -> Result<[u8; TAR_BLOCK_SIZE], StepCacheError> {
    let mode = if executable { MODE_EXECUTABLE } else { MODE_REGULAR };
    let mut header = [0_u8; TAR_BLOCK_SIZE];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    let size_octal = format!("{size:011o}\0");
    if size_octal.len() != 12 {
        return Err(StepCacheError::InvalidArchive("entry size exceeds ustar limit".to_owned()));
    }
    header[124..136].copy_from_slice(size_octal.as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].fill(b' ');
    header[156] = typeflag;
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    if !prefix.is_empty() {
        header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    let checksum: u32 = header.iter().map(|&byte| u32::from(byte)).sum();
    let checksum_str = format!("{checksum:06o}\0 ");
    header[148..156].copy_from_slice(checksum_str.as_bytes());
    Ok(header)
}

fn split_ustar_path(path: &str) -> Option<(&str, &str)> {
    if path.len() <= 100 {
        return Some(("", path));
    }
    for (idx, ch) in path.char_indices() {
        if ch == '/' {
            let prefix = &path[..idx];
            let name = &path[idx + 1..];
            if prefix.len() <= 155 && !name.is_empty() && name.len() <= 100 {
                return Some((prefix, name));
            }
        }
    }
    None
}

fn verify_ustar_checksum(header: &[u8]) -> Result<(), StepCacheError> {
    let expected = parse_tar_octal(&header[148..156])?;
    let mut actual: u64 = 0;
    for (idx, &byte) in header.iter().enumerate() {
        let value = if (148..156).contains(&idx) { b' ' } else { byte };
        actual = actual.saturating_add(u64::from(value));
    }
    if actual != expected {
        return Err(StepCacheError::InvalidArchive("tar header checksum mismatch".to_owned()));
    }
    Ok(())
}

fn parse_ustar_path(header: &[u8]) -> Result<String, StepCacheError> {
    let name = read_nul_terminated(&header[..100])?;
    let prefix = read_nul_terminated(&header[345..500])?;
    if prefix.is_empty() { Ok(name.to_owned()) } else { Ok(format!("{prefix}/{name}")) }
}

fn read_nul_terminated(bytes: &[u8]) -> Result<&str, StepCacheError> {
    let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end])
        .map_err(|_| StepCacheError::InvalidArchive("non-UTF-8 tar path".to_owned()))
}

fn parse_tar_octal(field: &[u8]) -> Result<u64, StepCacheError> {
    let text = read_nul_terminated(field)?.trim();
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8)
        .map_err(|_| StepCacheError::InvalidArchive(format!("invalid octal field {text:?}")))
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    fn parse_cache_spec(toml_fragment: &str) -> crate::config::StepCacheSpec {
        let full = format!(
            "[nix]\nenabled = false\n[[steps]]\nname = \"build\"\ncommand = \"true\"\n\
             [[steps.cache]]\n{toml_fragment}\n"
        );
        crate::config::CiConfig::parse_toml(&full).unwrap().steps[0].cache[0].clone()
    }

    #[test]
    fn hash_files_is_deterministic_ignores_missing_globs_and_rejects_symlinks() {
        let repo = TempDir::new("garimpo-cache-hash");
        repo.write("Cargo.lock", b"version = 3\n");
        repo.write("crates/a/Cargo.toml", b"[package]\nname = \"a\"\n");

        let patterns = vec![
            "Cargo.lock".to_owned(),
            "missing.lock".to_owned(),
            "crates/**/Cargo.toml".to_owned(),
        ];
        let digest1 = crate::step_cache::hash_files(&repo.0, &patterns).unwrap();
        let digest2 = crate::step_cache::hash_files(&repo.0, &patterns).unwrap();
        assert_eq!(digest1.len(), 64);
        assert_eq!(digest1, digest2);

        repo.write("Cargo.lock", b"version = 4\n");
        let digest3 = crate::step_cache::hash_files(&repo.0, &patterns).unwrap();
        assert_ne!(digest1, digest3);

        let outside = TempDir::new("garimpo-cache-outside");
        outside.write("secret.txt", b"secret");
        std::os::unix::fs::symlink(outside.0.join("secret.txt"), repo.0.join("escaped.lock"))
            .unwrap();
        let err = crate::step_cache::hash_files(&repo.0, &["escaped.lock".to_owned()]).unwrap_err();
        assert!(matches!(err, crate::step_cache::StepCacheError::SymlinkRejected(_)));
        let glob_err = crate::step_cache::hash_files(&repo.0, &["*.lock".to_owned()]).unwrap_err();
        assert!(matches!(glob_err, crate::step_cache::StepCacheError::SymlinkRejected(_)));
    }

    #[test]
    fn round_trips_workspace_home_executable_and_long_paths() {
        let store_dir = TempDir::new("garimpo-cache-store");
        let store = crate::step_cache::StepCacheStore::new(
            store_dir.0.clone(),
            crate::step_cache::StepCacheConfig::default(),
        );
        let ws1 = TempDir::new("garimpo-cache-ws1");
        let home1 = TempDir::new("garimpo-cache-home1");
        ws1.write("Cargo.lock", b"lock-v1");
        ws1.write("target/bin/tool", b"#!/bin/sh\necho ok\n");
        std::fs::set_permissions(
            ws1.0.join("target/bin/tool"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let long_rel =
            format!("target/{}/{}/{}/deep.txt", "a".repeat(90), "b".repeat(90), "c".repeat(90));
        assert!(long_rel.len() > 260);
        ws1.write(&long_rel, b"deep-value");
        home1.write(".cargo/registry/cache/crate-1.crate", b"crate-bytes");

        let spec = parse_cache_spec(
            r#"
paths = ["target", "~/.cargo/registry/cache"]
key = 'cargo-{os}-{arch}-{hash_files("Cargo.lock")}'
restore_keys = ["cargo-{os}-{arch}-"]
"#,
        );
        let evaluated = crate::step_cache::EvaluatedStepCache::evaluate(
            &ws1.0,
            crate::NixSystem::X86_64Linux,
            &spec,
        )
        .unwrap();
        let scope =
            crate::step_cache::CacheScope::from_run(7, "main", "refs/heads/main", None, false);

        let miss = store.restore_at(&scope, &evaluated, &ws1.0, &home1.0, 1_000).unwrap();
        assert_eq!(miss.hit, crate::step_cache::RestoreHitKind::Miss);

        let saved = store.save_at(&scope, &evaluated, &miss, &ws1.0, &home1.0, 1_000).unwrap();
        assert!(matches!(saved, crate::step_cache::SaveOutcome::Saved { file_count: 3, .. }));

        let ws2 = TempDir::new("garimpo-cache-ws2");
        let home2 = TempDir::new("garimpo-cache-home2");
        ws2.write("Cargo.lock", b"lock-v1");
        let hit = store.restore_at(&scope, &evaluated, &ws2.0, &home2.0, 1_100).unwrap();
        assert_eq!(hit.hit, crate::step_cache::RestoreHitKind::Exact);
        assert_eq!(hit.file_count, 3);
        assert_eq!(std::fs::read(ws2.0.join("target/bin/tool")).unwrap(), b"#!/bin/sh\necho ok\n");
        let mode = std::fs::metadata(ws2.0.join("target/bin/tool")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(std::fs::read(ws2.0.join(&long_rel)).unwrap(), b"deep-value");
        assert_eq!(
            std::fs::read(home2.0.join(".cargo/registry/cache/crate-1.crate")).unwrap(),
            b"crate-bytes"
        );

        let skipped = store.save_at(&scope, &evaluated, &hit, &ws2.0, &home2.0, 1_100).unwrap();
        assert!(matches!(skipped, crate::step_cache::SaveOutcome::Skipped { .. }));
    }

    #[test]
    fn enforces_branch_isolation_and_prefix_fallback() {
        let store_dir = TempDir::new("garimpo-cache-branch");
        let store = crate::step_cache::StepCacheStore::new(
            store_dir.0.clone(),
            crate::step_cache::StepCacheConfig::default(),
        );
        let spec = parse_cache_spec(
            r#"
paths = ["target"]
key = 'cargo-{os}-{arch}-{hash_files("Cargo.lock")}'
restore_keys = ["cargo-{os}-{arch}-"]
"#,
        );

        let main_scope =
            crate::step_cache::CacheScope::from_run(42, "main", "refs/heads/main", None, false);
        let ws_main = TempDir::new("garimpo-cache-main");
        let home = TempDir::new("garimpo-cache-home");
        ws_main.write("Cargo.lock", b"main-lock-v1");
        ws_main.write("target/dep.txt", b"from-main");
        let eval_main = crate::step_cache::EvaluatedStepCache::evaluate(
            &ws_main.0,
            crate::NixSystem::X86_64Linux,
            &spec,
        )
        .unwrap();
        let miss = store.restore_at(&main_scope, &eval_main, &ws_main.0, &home.0, 1_000).unwrap();
        drop(store.save_at(&main_scope, &eval_main, &miss, &ws_main.0, &home.0, 1_000).unwrap());

        let pr_scope = crate::step_cache::CacheScope::from_run(
            42,
            "main",
            "refs/heads/feature/bump-dep",
            Some(99),
            true,
        );
        let ws_pr = TempDir::new("garimpo-cache-pr");
        ws_pr.write("Cargo.lock", b"pr-lock-v2");
        let eval_pr = crate::step_cache::EvaluatedStepCache::evaluate(
            &ws_pr.0,
            crate::NixSystem::X86_64Linux,
            &spec,
        )
        .unwrap();
        let fallback = store.restore_at(&pr_scope, &eval_pr, &ws_pr.0, &home.0, 1_050).unwrap();
        assert_eq!(fallback.hit, crate::step_cache::RestoreHitKind::Fallback);
        assert_eq!(fallback.matched_key.as_deref(), Some(eval_main.key.as_str()));
        assert!(!fallback.matched_in_writable_scope);
        assert_eq!(std::fs::read(ws_pr.0.join("target/dep.txt")).unwrap(), b"from-main");

        ws_pr.write("target/dep.txt", b"from-pr");
        let pr_saved =
            store.save_at(&pr_scope, &eval_pr, &fallback, &ws_pr.0, &home.0, 1_050).unwrap();
        assert!(matches!(pr_saved, crate::step_cache::SaveOutcome::Saved { .. }));

        let ws_main_check = TempDir::new("garimpo-cache-main-check");
        let main_hit =
            store.restore_at(&main_scope, &eval_main, &ws_main_check.0, &home.0, 1_100).unwrap();
        assert_eq!(main_hit.hit, crate::step_cache::RestoreHitKind::Exact);
        assert_eq!(std::fs::read(ws_main_check.0.join("target/dep.txt")).unwrap(), b"from-main");

        let other_pr_scope = crate::step_cache::CacheScope::from_run(
            42,
            "main",
            "refs/heads/other-branch",
            Some(100),
            true,
        );
        let ws_other = TempDir::new("garimpo-cache-other-pr");
        let other_fallback =
            store.restore_at(&other_pr_scope, &eval_pr, &ws_other.0, &home.0, 1_150).unwrap();
        assert_eq!(other_fallback.hit, crate::step_cache::RestoreHitKind::Fallback);
        assert_eq!(other_fallback.matched_key.as_deref(), Some(eval_main.key.as_str()));
        assert_eq!(std::fs::read(ws_other.0.join("target/dep.txt")).unwrap(), b"from-main");
    }

    #[test]
    fn respects_pull_and_push_policies() {
        let store_dir = TempDir::new("garimpo-cache-policy");
        let store = crate::step_cache::StepCacheStore::new(
            store_dir.0.clone(),
            crate::step_cache::StepCacheConfig::default(),
        );
        let scope =
            crate::step_cache::CacheScope::from_run(5, "main", "refs/heads/main", None, false);
        let ws = TempDir::new("garimpo-cache-policy-ws");
        let home = TempDir::new("garimpo-cache-policy-home");
        ws.write("target/v.txt", b"v1");

        let pull_spec = parse_cache_spec("paths = [\"target\"]\nkey = \"k1\"\npolicy = \"pull\"");
        let eval_pull = crate::step_cache::EvaluatedStepCache::evaluate(
            &ws.0,
            crate::NixSystem::X86_64Linux,
            &pull_spec,
        )
        .unwrap();
        let miss = store.restore_at(&scope, &eval_pull, &ws.0, &home.0, 100).unwrap();
        let skipped = store.save_at(&scope, &eval_pull, &miss, &ws.0, &home.0, 100).unwrap();
        assert!(matches!(skipped, crate::step_cache::SaveOutcome::Skipped { .. }));

        let push_spec = parse_cache_spec("paths = [\"target\"]\nkey = \"k1\"\npolicy = \"push\"");
        let eval_push = crate::step_cache::EvaluatedStepCache::evaluate(
            &ws.0,
            crate::NixSystem::X86_64Linux,
            &push_spec,
        )
        .unwrap();
        let saved1 = store.save_at(&scope, &eval_push, &miss, &ws.0, &home.0, 100).unwrap();
        assert!(matches!(saved1, crate::step_cache::SaveOutcome::Saved { .. }));

        ws.write("target/v.txt", b"v2");
        let saved2 = store.save_at(&scope, &eval_push, &miss, &ws.0, &home.0, 200).unwrap();
        assert!(matches!(saved2, crate::step_cache::SaveOutcome::Saved { .. }));

        let ws2 = TempDir::new("garimpo-cache-policy-ws2");
        let hit = store.restore_at(&scope, &eval_pull, &ws2.0, &home.0, 250).unwrap();
        assert_eq!(hit.hit, crate::step_cache::RestoreHitKind::Exact);
        assert_eq!(std::fs::read(ws2.0.join("target/v.txt")).unwrap(), b"v2");
    }

    #[test]
    fn rejects_symlinks_on_save_and_corrupted_tar_entries_on_restore() {
        let store_dir = TempDir::new("garimpo-cache-safety");
        let store = crate::step_cache::StepCacheStore::new(
            store_dir.0.clone(),
            crate::step_cache::StepCacheConfig::default(),
        );
        let scope =
            crate::step_cache::CacheScope::from_run(1, "main", "refs/heads/main", None, false);
        let ws = TempDir::new("garimpo-cache-safety-ws");
        let home = TempDir::new("garimpo-cache-safety-home");
        let outside = TempDir::new("garimpo-cache-safety-out");
        outside.write("x.txt", b"outside");
        std::os::unix::fs::symlink(&outside.0, ws.0.join("target")).unwrap();

        let spec = parse_cache_spec("paths = [\"target\"]\nkey = \"safe-k\"");
        let eval = crate::step_cache::EvaluatedStepCache::evaluate(
            &ws.0,
            crate::NixSystem::X86_64Linux,
            &spec,
        )
        .unwrap();
        let miss = crate::step_cache::RestoreOutcome {
            hit: crate::step_cache::RestoreHitKind::Miss,
            matched_key: None,
            restored_bytes: 0,
            file_count: 0,
            matched_in_writable_scope: false,
        };
        let err = store.save_at(&scope, &eval, &miss, &ws.0, &home.0, 100).unwrap_err();
        assert!(matches!(err, crate::step_cache::StepCacheError::SymlinkRejected(_)));

        let bad_archive = store_dir.0.join("bad.tar.zst");
        let mut encoder = zstd::stream::write::Encoder::new(
            std::fs::File::create(&bad_archive).unwrap(),
            crate::step_cache::ZSTD_LEVEL,
        )
        .unwrap();
        let bad_header =
            crate::step_cache::build_ustar_header("", "w/../escape.txt", 0, false, b'0').unwrap();
        encoder.write_all(&bad_header).unwrap();
        encoder.write_all(&[0_u8; crate::step_cache::TAR_TRAILER_SIZE]).unwrap();
        drop(encoder.finish().unwrap());

        let extract_ws = TempDir::new("garimpo-cache-extract-ws");
        let extract_err = crate::step_cache::extract_cache_archive(
            &bad_archive,
            &extract_ws.0,
            &home.0,
            1024 * 1024,
        )
        .unwrap_err();
        assert!(matches!(extract_err, crate::step_cache::StepCacheError::InvalidPath { .. }));
    }

    #[test]
    fn concurrent_readers_and_writers_share_key_without_corruption() {
        let store_dir = TempDir::new("garimpo-cache-conc");
        let store = std::sync::Arc::new(crate::step_cache::StepCacheStore::new(
            store_dir.0.clone(),
            crate::step_cache::StepCacheConfig::default(),
        ));
        let scope =
            crate::step_cache::CacheScope::from_run(11, "main", "refs/heads/main", None, false);
        let spec = parse_cache_spec("paths = [\"target\"]\nkey = \"shared-k\"\npolicy = \"push\"");
        let ws_init = TempDir::new("garimpo-cache-conc-init");
        let home_init = TempDir::new("garimpo-cache-conc-home");
        let expected_payload = vec![b'z'; 32_768];
        ws_init.write("target/blob.bin", &expected_payload);
        let eval = crate::step_cache::EvaluatedStepCache::evaluate(
            &ws_init.0,
            crate::NixSystem::X86_64Linux,
            &spec,
        )
        .unwrap();
        let miss = crate::step_cache::RestoreOutcome {
            hit: crate::step_cache::RestoreHitKind::Miss,
            matched_key: None,
            restored_bytes: 0,
            file_count: 0,
            matched_in_writable_scope: false,
        };
        drop(store.save_at(&scope, &eval, &miss, &ws_init.0, &home_init.0, 500).unwrap());

        let mut handles = Vec::new();
        for idx in 0..8_u32 {
            let store = std::sync::Arc::clone(&store);
            let scope = scope.clone();
            let eval = eval.clone();
            let miss = miss.clone();
            let expected = expected_payload.clone();
            handles.push(std::thread::spawn(move || {
                let ws = TempDir::new(&format!("garimpo-cache-worker-{idx}"));
                let home = TempDir::new(&format!("garimpo-cache-home-{idx}"));
                for iter in 0..5_u64 {
                    if idx % 2 == 0 {
                        ws.write("target/blob.bin", &expected);
                        let saved = store
                            .save_at(&scope, &eval, &miss, &ws.0, &home.0, 600 + iter)
                            .unwrap();
                        assert!(matches!(saved, crate::step_cache::SaveOutcome::Saved { .. }));
                    } else {
                        let read_eval = crate::step_cache::EvaluatedStepCache {
                            spec: crate::config::StepCacheSpec {
                                policy: crate::config::CachePolicy::Pull,
                                ..eval.spec.clone()
                            },
                            ..eval.clone()
                        };
                        let outcome = store
                            .restore_at(&scope, &read_eval, &ws.0, &home.0, 600 + iter)
                            .unwrap();
                        assert_eq!(outcome.hit, crate::step_cache::RestoreHitKind::Exact);
                        assert_eq!(std::fs::read(ws.0.join("target/blob.bin")).unwrap(), expected);
                    }
                }
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
    }

    #[test]
    fn evicts_idle_and_lru_entries_while_preserving_recently_accessed() {
        let store_dir = TempDir::new("garimpo-cache-evict");
        let config = crate::step_cache::StepCacheConfig {
            max_bytes: 3_300,
            idle_ttl: std::time::Duration::from_secs(100),
        };
        let store = crate::step_cache::StepCacheStore::new(store_dir.0.clone(), config);
        let scope =
            crate::step_cache::CacheScope::from_run(3, "main", "refs/heads/main", None, false);
        let home = TempDir::new("garimpo-cache-evict-home");

        let mut payload = Vec::with_capacity(4_096);
        let mut state: u32 = 0x1234_5678;
        for _ in 0..1_200 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            payload.push(u8::try_from(state >> 24).unwrap());
        }

        let make_eval = |key: &str| {
            let spec = parse_cache_spec(&format!("paths = [\"target\"]\nkey = \"{key}\""));
            crate::step_cache::EvaluatedStepCache::evaluate(
                &home.0,
                crate::NixSystem::X86_64Linux,
                &spec,
            )
            .unwrap()
        };
        let miss = crate::step_cache::RestoreOutcome {
            hit: crate::step_cache::RestoreHitKind::Miss,
            matched_key: None,
            restored_bytes: 0,
            file_count: 0,
            matched_in_writable_scope: false,
        };

        let ws_a = TempDir::new("garimpo-cache-evict-a");
        ws_a.write("target/a.bin", &payload);
        let eval_a = make_eval("entry-a");
        drop(store.save_at(&scope, &eval_a, &miss, &ws_a.0, &home.0, 1_000).unwrap());

        let ws_b = TempDir::new("garimpo-cache-evict-b");
        ws_b.write("target/b.bin", &payload);
        let eval_b = make_eval("entry-b");
        drop(store.save_at(&scope, &eval_b, &miss, &ws_b.0, &home.0, 1_010).unwrap());

        let ws_touch = TempDir::new("garimpo-cache-evict-touch");
        let touched = store.restore_at(&scope, &eval_a, &ws_touch.0, &home.0, 1_050).unwrap();
        assert_eq!(touched.hit, crate::step_cache::RestoreHitKind::Exact);

        let ws_c = TempDir::new("garimpo-cache-evict-c");
        ws_c.write("target/c.bin", &payload);
        let eval_c = make_eval("entry-c");
        drop(store.save_at(&scope, &eval_c, &miss, &ws_c.0, &home.0, 1_060).unwrap());

        let check_b = store.restore_at(&scope, &eval_b, &ws_touch.0, &home.0, 1_065).unwrap();
        assert_eq!(check_b.hit, crate::step_cache::RestoreHitKind::Miss);
        let check_a = store.restore_at(&scope, &eval_a, &ws_touch.0, &home.0, 1_065).unwrap();
        assert_eq!(check_a.hit, crate::step_cache::RestoreHitKind::Exact);

        let ttl_report = store.evict_at(1_250).unwrap();
        assert!(ttl_report.evicted_entries >= 2);
        let expired = store.restore_at(&scope, &eval_a, &ws_touch.0, &home.0, 1_250).unwrap();
        assert_eq!(expired.hit, crate::step_cache::RestoreHitKind::Miss);
    }
}
