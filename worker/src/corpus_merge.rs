use sha2::Digest as _;
use std::io::Write as _;

pub const BACKUP_DIR_PREFIX: &str = ".merge-backup-";
pub const STATE_FILE_PREFIX: &str = ".minimization-";
pub const STATE_FILE_SUFFIX: &str = ".json";
pub const STATE_TMP_SUFFIX: &str = ".tmp";
pub const MIN_SLOT_SECONDS_FOR_MERGE: u32 = 2;

const STATE_FILE_BYTES_MAX: usize = 4_096;
const RECOVERY_PROJECTS_MAX: usize = 4_096;
const RECOVERY_CORPUS_ENTRIES_MAX: usize = 4_096;
const EMPTY_CHECK_ENTRIES_MAX: usize = 1_024;
const SIMPLE_UUID_HEX_LEN: usize = 32;
const HYPHENATED_UUID_LEN: usize = 36;

const _: () = assert!(MIN_SLOT_SECONDS_FOR_MERGE >= 2);
const _: () = assert!(STATE_FILE_BYTES_MAX > 0);
const _: () = assert!(RECOVERY_PROJECTS_MAX > 0);
const _: () = assert!(RECOVERY_CORPUS_ENTRIES_MAX > 0);
const _: () = assert!(EMPTY_CHECK_ENTRIES_MAX > 0);
const _: () = assert!(STATE_TMP_SUFFIX.len() <= STATE_FILE_SUFFIX.len());
const _: () = assert!(
    BACKUP_DIR_PREFIX.len() + SIMPLE_UUID_HEX_LEN + 1 < artifacts::layout::SEGMENT_BYTES_MAX
);
const _: () = assert!(
    BACKUP_DIR_PREFIX.len()
        <= artifacts::corpus::STAGING_DIR_PREFIX.len()
            + artifacts::corpus::MERGE_CONTROL_SUFFIX.len()
);
const _: () = assert!(
    runner::corpus_merge::STAGING_DIR_PREFIX.len() == artifacts::corpus::STAGING_DIR_PREFIX.len()
);
const _: () = assert!(
    runner::corpus_merge::MERGE_CONTROL_SUFFIX.len()
        == artifacts::corpus::MERGE_CONTROL_SUFFIX.len()
);

type CorpusLockMap =
    std::collections::BTreeMap<(String, String), std::sync::Weak<tokio::sync::Mutex<()>>>;

#[derive(Default)]
pub struct CorpusLocks {
    locks: std::sync::Mutex<CorpusLockMap>,
}

impl CorpusLocks {
    #[must_use]
    pub fn for_target(
        &self,
        project_slug: &str,
        target_name: &str,
    ) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        assert_ne!(project_slug, "");
        assert_ne!(target_name, "");
        let key = (project_slug.to_owned(), target_name.to_owned());
        let mut guard = self.locks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.retain(|_, weak| weak.strong_count() > 0);
        if let Some(existing) = guard.get(&key).and_then(std::sync::Weak::upgrade) {
            return existing;
        }
        let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        guard.insert(key.clone(), std::sync::Arc::downgrade(&lock));
        assert!(guard.contains_key(&key), "inserted corpus lock key must be present");
        lock
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MinimizationState {
    pub runs_since_last_merge: u32,
    #[serde(default)]
    pub last_minimized_at_unix_seconds: Option<i64>,
}

impl MinimizationState {
    #[must_use]
    pub fn last_minimized_at(self) -> Option<time::OffsetDateTime> {
        self.last_minimized_at_unix_seconds
            .and_then(|seconds| time::OffsetDateTime::from_unix_timestamp(seconds).ok())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub restored_from_backup: usize,
    pub removed_staging_dirs: usize,
    pub removed_control_files: usize,
    pub removed_backup_dirs: usize,
    pub removed_temp_files: usize,
}

impl RecoveryReport {
    #[must_use]
    pub const fn any_action(self) -> bool {
        self.restored_from_backup > 0
            || self.removed_staging_dirs > 0
            || self.removed_control_files > 0
            || self.removed_backup_dirs > 0
            || self.removed_temp_files > 0
    }

    fn merge(&mut self, other: Self) {
        self.restored_from_backup =
            self.restored_from_backup.saturating_add(other.restored_from_backup);
        self.removed_staging_dirs =
            self.removed_staging_dirs.saturating_add(other.removed_staging_dirs);
        self.removed_control_files =
            self.removed_control_files.saturating_add(other.removed_control_files);
        self.removed_backup_dirs =
            self.removed_backup_dirs.saturating_add(other.removed_backup_dirs);
        self.removed_temp_files = self.removed_temp_files.saturating_add(other.removed_temp_files);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwapOutcome {
    Swapped { staged_files: std::num::NonZeroUsize, staged_bytes: u64 },
    RejectedEmpty,
    RejectedUnsafe(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MinimizationOutcome {
    Skipped(artifacts::corpus::SkipReason),
    SkippedSlotTooShort,
    Minimized {
        before_files: usize,
        before_bytes: u64,
        before_truncated: bool,
        after_files: std::num::NonZeroUsize,
        after_bytes: u64,
        elapsed: std::time::Duration,
        triggers: Vec<artifacts::corpus::MinimizationTrigger>,
    },
    Failed {
        reason: String,
        elapsed: std::time::Duration,
    },
    Stopped(crate::process::StopCause),
}

pub struct MinimizationParams<'a> {
    pub spec: &'a runner::RunSpec,
    pub binary_path: &'a str,
    pub data_root: &'a std::path::Path,
    pub schedule: crate::batch::PollSchedule,
    pub budget: runner::ResourceBudget,
    pub policy: artifacts::corpus::MinimizationPolicy,
    pub now: time::OffsetDateTime,
}

#[expect(
    clippy::disallowed_methods,
    reason = "worker corpus cooldown timestamp uses wall clock outside any database transaction"
)]
#[must_use]
pub fn current_utc_time() -> time::OffsetDateTime {
    time::OffsetDateTime::from(std::time::SystemTime::now())
}

#[must_use]
pub fn derive_merge_run_id(fuzz_run_id: uuid::Uuid) -> uuid::Uuid {
    let mut hasher = sha2::Sha256::new();
    hasher.update(b"garimpo-corpus-merge-v1");
    hasher.update(fuzz_run_id.as_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let derived = uuid::Uuid::from_bytes(bytes);
    assert!(!derived.is_nil());
    assert_ne!(derived, fuzz_run_id);
    derived
}

#[must_use]
pub fn compute_merge_deadline(
    slot_deadline: std::num::NonZeroU32,
    max_deadline: std::num::NonZeroU32,
) -> Option<std::num::NonZeroU32> {
    let total = slot_deadline.get();
    if total < MIN_SLOT_SECONDS_FOR_MERGE {
        return None;
    }
    let reserve_fuzz = (total / 3).max(1);
    let max_merge = total.saturating_sub(reserve_fuzz).max(1);
    let bounded = max_merge
        .min(runner::corpus_merge::DEFAULT_MERGE_DEADLINE_SECONDS.get())
        .min(max_deadline.get());
    let deadline = std::num::NonZeroU32::new(bounded)?;
    assert!(deadline.get() < total);
    assert!(deadline.get() <= max_deadline.get());
    Some(deadline)
}

#[must_use]
pub fn remaining_fuzz_deadline(
    slot_deadline: std::num::NonZeroU32,
    elapsed: std::time::Duration,
) -> std::num::NonZeroU32 {
    let elapsed_secs = u32::try_from(elapsed.as_secs()).unwrap_or(u32::MAX);
    let remaining = slot_deadline.get().saturating_sub(elapsed_secs).max(1);
    assert!(remaining >= 1);
    assert!(remaining <= slot_deadline.get());
    std::num::NonZeroU32::new(remaining)
        .unwrap_or_else(|| unreachable!("max(1) is always non-zero"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MergeArtifactKind<'a> {
    Staging { target: &'a str },
    Control { target: &'a str },
    Backup { target: &'a str },
    StateTemp { target: &'a str },
}

fn is_valid_target_component(target: &str) -> bool {
    !target.is_empty()
        && target.len() <= artifacts::layout::SEGMENT_BYTES_MAX
        && !target.starts_with('.')
        && !target.starts_with('-')
        && target
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn strip_uuid_dash_prefix(rest: &str) -> Option<&str> {
    let bytes = rest.as_bytes();
    if bytes.len() > SIMPLE_UUID_HEX_LEN
        && bytes[SIMPLE_UUID_HEX_LEN] == b'-'
        && bytes[..SIMPLE_UUID_HEX_LEN].iter().all(u8::is_ascii_hexdigit)
    {
        return Some(&rest[SIMPLE_UUID_HEX_LEN + 1..]);
    }
    if bytes.len() > HYPHENATED_UUID_LEN
        && bytes[HYPHENATED_UUID_LEN] == b'-'
        && uuid::Uuid::try_parse(&rest[..HYPHENATED_UUID_LEN]).is_ok()
    {
        return Some(&rest[HYPHENATED_UUID_LEN + 1..]);
    }
    None
}

fn parse_merge_artifact_name(name: &str) -> Option<MergeArtifactKind<'_>> {
    if let Some(rest) = name.strip_prefix(BACKUP_DIR_PREFIX) {
        let target = strip_uuid_dash_prefix(rest)?;
        return is_valid_target_component(target).then_some(MergeArtifactKind::Backup { target });
    }
    if let Some(rest) = name.strip_prefix(artifacts::corpus::STAGING_DIR_PREFIX) {
        let tail = strip_uuid_dash_prefix(rest)?;
        if let Some(target) = tail.strip_suffix(artifacts::corpus::MERGE_CONTROL_SUFFIX) {
            return is_valid_target_component(target)
                .then_some(MergeArtifactKind::Control { target });
        }
        return is_valid_target_component(tail)
            .then_some(MergeArtifactKind::Staging { target: tail });
    }
    if let Some(rest) = name.strip_prefix(STATE_FILE_PREFIX)
        && let Some(target) = rest.strip_suffix(STATE_TMP_SUFFIX)
    {
        return is_valid_target_component(target)
            .then_some(MergeArtifactKind::StateTemp { target });
    }
    None
}

fn sync_dir_best_effort(dir: &std::path::Path) {
    match std::fs::File::open(dir) {
        Ok(handle) => {
            if let Err(error) = handle.sync_all() {
                tracing::debug!(%error, path = %dir.display(), "directory sync_all failed");
            }
        },
        Err(error) => {
            tracing::debug!(%error, path = %dir.display(), "open directory for sync_all failed");
        },
    }
}

fn dir_has_any_regular_file(dir: &std::path::Path) -> Result<bool, crate::batch::BatchError> {
    let entries = std::fs::read_dir(dir)
        .map_err(|source| crate::batch::BatchError::Io { context: "read corpus dir", source })?;
    for (seen, entry) in entries.enumerate() {
        if seen >= EMPTY_CHECK_ENTRIES_MAX {
            return Ok(true);
        }
        let entry = entry.map_err(|source| crate::batch::BatchError::Io {
            context: "read corpus dir entry",
            source,
        })?;
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let file_type = entry.file_type().map_err(|source| crate::batch::BatchError::Io {
            context: "stat corpus dir entry",
            source,
        })?;
        if file_type.is_file() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn remove_dir_safe(path: &std::path::Path) -> Result<bool, crate::batch::BatchError> {
    assert!(!path.as_os_str().is_empty());
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(crate::batch::BatchError::UnsafePath(format!(
                    "refusing to remove symlink or non-directory at {}",
                    path.display(),
                )));
            }
            std::fs::remove_dir_all(path).map_err(|source| crate::batch::BatchError::Io {
                context: "remove merge directory",
                source,
            })?;
            Ok(true)
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(source) => {
            Err(crate::batch::BatchError::Io { context: "stat merge directory", source })
        },
    }
}

fn remove_file_safe(path: &std::path::Path) -> Result<bool, crate::batch::BatchError> {
    assert!(!path.as_os_str().is_empty());
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                return Err(crate::batch::BatchError::UnsafePath(format!(
                    "refusing to remove symlink or non-file at {}",
                    path.display(),
                )));
            }
            std::fs::remove_file(path).map_err(|source| crate::batch::BatchError::Io {
                context: "remove merge control file",
                source,
            })?;
            Ok(true)
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(source) => {
            Err(crate::batch::BatchError::Io { context: "stat merge control file", source })
        },
    }
}

fn state_file_rel(
    project_slug: &str,
    target_name: &str,
    suffix: &str,
) -> Result<artifacts::layout::RelativePath, crate::batch::BatchError> {
    assert_ne!(suffix, "");
    let layout = artifacts::layout::Layout::for_project(project_slug)
        .map_err(crate::batch::BatchError::Layout)?;
    let target_dir = layout.corpus_dir(target_name).map_err(crate::batch::BatchError::Layout)?;
    drop(target_dir);
    let corpus_root =
        layout.project_dir().join_segment("corpus").map_err(crate::batch::BatchError::Layout)?;
    let name = format!("{STATE_FILE_PREFIX}{target_name}{suffix}");
    corpus_root.join_segment(&name).map_err(crate::batch::BatchError::Layout)
}

pub fn load_minimization_state(
    data_root: &std::path::Path,
    project_slug: &str,
    target_name: &str,
) -> Result<MinimizationState, crate::batch::BatchError> {
    let rel = state_file_rel(project_slug, target_name, STATE_FILE_SUFFIX)?;
    crate::batch::verify_no_symlink_components(data_root, rel.as_str())?;
    let path = data_root.join(rel.as_str());
    match std::fs::symlink_metadata(&path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                return Err(crate::batch::BatchError::UnsafePath(format!(
                    "minimization state path is not a regular file: {}",
                    path.display(),
                )));
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(MinimizationState::default());
        },
        Err(source) => {
            return Err(crate::batch::BatchError::Io {
                context: "stat minimization state file",
                source,
            });
        },
    }
    let raw = match crate::batch::read_bounded_utf8_file(
        &path,
        STATE_FILE_BYTES_MAX,
        "read minimization state file",
    ) {
        Ok(raw) => raw,
        Err(error) => {
            tracing::warn!(
                %error,
                path = %path.display(),
                "unreadable minimization state; resetting",
            );
            return Ok(MinimizationState::default());
        },
    };
    match serde_json::from_str::<MinimizationState>(&raw) {
        Ok(mut state) => {
            if let Some(seconds) = state.last_minimized_at_unix_seconds
                && time::OffsetDateTime::from_unix_timestamp(seconds).is_err()
            {
                tracing::warn!(
                    seconds,
                    path = %path.display(),
                    "out-of-range minimization timestamp; clearing cooldown",
                );
                state.last_minimized_at_unix_seconds = None;
            }
            Ok(state)
        },
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "corrupt minimization state; resetting");
            Ok(MinimizationState::default())
        },
    }
}

pub fn save_minimization_state(
    data_root: &std::path::Path,
    project_slug: &str,
    target_name: &str,
    state: MinimizationState,
) -> Result<(), crate::batch::BatchError> {
    let rel = state_file_rel(project_slug, target_name, STATE_FILE_SUFFIX)?;
    let tmp_rel = state_file_rel(project_slug, target_name, STATE_TMP_SUFFIX)?;
    assert_ne!(rel, tmp_rel);
    crate::batch::verify_no_symlink_components(data_root, rel.as_str())?;
    crate::batch::verify_no_symlink_components(data_root, tmp_rel.as_str())?;
    let path = data_root.join(rel.as_str());
    let tmp_path = data_root.join(tmp_rel.as_str());
    let Some(parent) = path.parent() else {
        unreachable!("minimization state path always has a parent directory");
    };
    assert_eq!(tmp_path.parent(), Some(parent));
    std::fs::create_dir_all(parent).map_err(|source| crate::batch::BatchError::Io {
        context: "create corpus root for minimization state",
        source,
    })?;
    let encoded = serde_json::to_vec(&state).map_err(|error| {
        crate::batch::BatchError::InvalidSpec(format!("serialize minimization state: {error}"))
    })?;
    assert!(encoded.len() <= STATE_FILE_BYTES_MAX);
    if let Ok(meta) = std::fs::symlink_metadata(&tmp_path) {
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(crate::batch::BatchError::UnsafePath(format!(
                "refusing non-regular temp state path: {}",
                tmp_path.display(),
            )));
        }
        std::fs::remove_file(&tmp_path).map_err(|source| crate::batch::BatchError::Io {
            context: "remove stale temp minimization state",
            source,
        })?;
    }
    let mut file =
        std::fs::OpenOptions::new().create_new(true).write(true).open(&tmp_path).map_err(
            |source| crate::batch::BatchError::Io {
                context: "create temp minimization state",
                source,
            },
        )?;
    if let Err(source) = file.write_all(&encoded).and_then(|()| file.sync_all()) {
        drop(file);
        if let Err(rm_err) = std::fs::remove_file(&tmp_path) {
            tracing::warn!(%rm_err, path = %tmp_path.display(), "failed to clean temp state file");
        }
        return Err(crate::batch::BatchError::Io {
            context: "write temp minimization state",
            source,
        });
    }
    drop(file);
    std::fs::rename(&tmp_path, &path).map_err(|source| crate::batch::BatchError::Io {
        context: "rename minimization state into place",
        source,
    })?;
    sync_dir_best_effort(parent);
    Ok(())
}

pub fn record_completed_fuzz_run(
    data_root: &std::path::Path,
    project_slug: &str,
    target_name: &str,
) -> Result<MinimizationState, crate::batch::BatchError> {
    let mut state = load_minimization_state(data_root, project_slug, target_name)?;
    state.runs_since_last_merge = state.runs_since_last_merge.saturating_add(1);
    assert!(state.runs_since_last_merge >= 1);
    save_minimization_state(data_root, project_slug, target_name, state)?;
    Ok(state)
}

pub fn recover_target_corpus(
    data_root: &std::path::Path,
    project_slug: &str,
    target_name: &str,
) -> Result<RecoveryReport, crate::batch::BatchError> {
    let layout = artifacts::layout::Layout::for_project(project_slug)
        .map_err(crate::batch::BatchError::Layout)?;
    let live_rel = layout.corpus_dir(target_name).map_err(crate::batch::BatchError::Layout)?;
    let corpus_root_rel =
        layout.project_dir().join_segment("corpus").map_err(crate::batch::BatchError::Layout)?;
    crate::batch::verify_no_symlink_components(data_root, corpus_root_rel.as_str())?;
    crate::batch::verify_no_symlink_components(data_root, live_rel.as_str())?;

    let corpus_root = data_root.join(corpus_root_rel.as_str());
    match std::fs::symlink_metadata(&corpus_root) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(crate::batch::BatchError::UnsafePath(format!(
                    "corpus root is not a regular directory: {}",
                    corpus_root.display(),
                )));
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RecoveryReport::default());
        },
        Err(source) => {
            return Err(crate::batch::BatchError::Io { context: "stat corpus root", source });
        },
    }

    let mut backups = Vec::new();
    let mut stagings = Vec::new();
    let mut controls = Vec::new();
    let mut state_temps = Vec::new();
    let entries = std::fs::read_dir(&corpus_root)
        .map_err(|source| crate::batch::BatchError::Io { context: "read corpus root", source })?;
    for (seen, entry) in entries.enumerate() {
        if seen >= RECOVERY_CORPUS_ENTRIES_MAX {
            tracing::warn!(
                limit = RECOVERY_CORPUS_ENTRIES_MAX,
                path = %corpus_root.display(),
                "corpus root entry count reached recovery scan cap",
            );
            break;
        }
        let entry = entry.map_err(|source| crate::batch::BatchError::Io {
            context: "read corpus root entry",
            source,
        })?;
        let name_os = entry.file_name();
        let Some(name) = name_os.to_str() else {
            continue;
        };
        let Some(kind) = parse_merge_artifact_name(name) else {
            continue;
        };
        match kind {
            MergeArtifactKind::Backup { target } if target == target_name => {
                let modified = std::fs::symlink_metadata(entry.path())
                    .ok()
                    .and_then(|meta| meta.modified().ok());
                backups.push((modified, entry.path()));
            },
            MergeArtifactKind::Staging { target } if target == target_name => {
                stagings.push(entry.path());
            },
            MergeArtifactKind::Control { target } if target == target_name => {
                controls.push(entry.path());
            },
            MergeArtifactKind::StateTemp { target } if target == target_name => {
                state_temps.push(entry.path());
            },
            MergeArtifactKind::Backup { .. }
            | MergeArtifactKind::Staging { .. }
            | MergeArtifactKind::Control { .. }
            | MergeArtifactKind::StateTemp { .. } => {},
        }
    }

    backups.sort_by(|(mod_a, path_a), (mod_b, path_b)| {
        mod_b.cmp(mod_a).then_with(|| path_a.cmp(path_b))
    });
    stagings.sort();
    controls.sort();
    state_temps.sort();

    let mut report = RecoveryReport::default();
    let live_path = data_root.join(live_rel.as_str());
    let (live_exists, live_has_files) = match std::fs::symlink_metadata(&live_path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(crate::batch::BatchError::UnsafePath(format!(
                    "live corpus path is not a regular directory: {}",
                    live_path.display(),
                )));
            }
            (true, dir_has_any_regular_file(&live_path)?)
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (false, false),
        Err(source) => {
            return Err(crate::batch::BatchError::Io { context: "stat live corpus dir", source });
        },
    };

    let mut restored_index: Option<usize> = None;
    if !live_has_files {
        for (index, (_, backup)) in backups.iter().enumerate() {
            let Ok(meta) = std::fs::symlink_metadata(backup) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                continue;
            }
            if !dir_has_any_regular_file(backup)? {
                continue;
            }
            if live_exists {
                let removed = remove_dir_safe(&live_path)?;
                assert!(removed);
            }
            std::fs::rename(backup, &live_path).map_err(|source| crate::batch::BatchError::Io {
                context: "restore corpus from backup directory",
                source,
            })?;
            sync_dir_best_effort(&corpus_root);
            restored_index = Some(index);
            report.restored_from_backup = 1;
            break;
        }
    }

    for (index, (_, backup)) in backups.iter().enumerate() {
        if restored_index == Some(index) {
            continue;
        }
        if remove_dir_safe(backup)? {
            report.removed_backup_dirs = report.removed_backup_dirs.saturating_add(1);
        }
    }
    for staging in &stagings {
        if remove_dir_safe(staging)? {
            report.removed_staging_dirs = report.removed_staging_dirs.saturating_add(1);
        }
    }
    for control in &controls {
        if remove_file_safe(control)? {
            report.removed_control_files = report.removed_control_files.saturating_add(1);
        }
    }
    for temp in &state_temps {
        if remove_file_safe(temp)? {
            report.removed_temp_files = report.removed_temp_files.saturating_add(1);
        }
    }

    Ok(report)
}

pub fn recover_all_corpora(
    data_root: &std::path::Path,
) -> Result<RecoveryReport, crate::batch::BatchError> {
    let projects_dir = data_root.join("projects");
    match std::fs::symlink_metadata(&projects_dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(crate::batch::BatchError::UnsafePath(format!(
                    "projects directory is not a regular directory: {}",
                    projects_dir.display(),
                )));
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RecoveryReport::default());
        },
        Err(source) => {
            return Err(crate::batch::BatchError::Io {
                context: "stat projects directory",
                source,
            });
        },
    }

    let mut total = RecoveryReport::default();
    let project_entries = std::fs::read_dir(&projects_dir).map_err(|source| {
        crate::batch::BatchError::Io { context: "read projects directory", source }
    })?;
    for (seen_projects, project_entry) in project_entries.enumerate() {
        if seen_projects >= RECOVERY_PROJECTS_MAX {
            tracing::warn!(
                limit = RECOVERY_PROJECTS_MAX,
                "projects directory count reached startup corpus recovery cap",
            );
            break;
        }
        let project_entry = project_entry.map_err(|source| crate::batch::BatchError::Io {
            context: "read project entry",
            source,
        })?;
        let file_type = match project_entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                tracing::warn!(
                    %error,
                    path = %project_entry.path().display(),
                    "skipping unreadable project entry during startup corpus recovery",
                );
                continue;
            },
        };
        if !file_type.is_dir() {
            continue;
        }
        let slug_os = project_entry.file_name();
        let Some(project_slug) = slug_os.to_str() else {
            continue;
        };
        if artifacts::layout::Layout::for_project(project_slug).is_err() {
            continue;
        }
        let corpus_root = project_entry.path().join("corpus");
        let corpus_meta = match std::fs::symlink_metadata(&corpus_root) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                tracing::warn!(
                    %error,
                    path = %corpus_root.display(),
                    "skipping unreadable corpus root during startup recovery",
                );
                continue;
            },
        };
        if corpus_meta.file_type().is_symlink() || !corpus_meta.file_type().is_dir() {
            tracing::warn!(
                path = %corpus_root.display(),
                "skipping non-regular corpus root during startup recovery",
            );
            continue;
        }
        let corpus_entries = match std::fs::read_dir(&corpus_root) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(
                    %error,
                    path = %corpus_root.display(),
                    "skipping unreadable corpus directory during startup recovery",
                );
                continue;
            },
        };
        let mut targets = std::collections::BTreeSet::new();
        for (seen, entry) in corpus_entries.enumerate() {
            if seen >= RECOVERY_CORPUS_ENTRIES_MAX {
                tracing::warn!(
                    limit = RECOVERY_CORPUS_ENTRIES_MAX,
                    path = %corpus_root.display(),
                    "corpus root entry count reached startup recovery scan cap",
                );
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    tracing::warn!(
                        %error,
                        path = %corpus_root.display(),
                        "skipping unreadable corpus entry during startup recovery",
                    );
                    continue;
                },
            };
            let name_os = entry.file_name();
            let Some(name) = name_os.to_str() else {
                continue;
            };
            let Some(kind) = parse_merge_artifact_name(name) else {
                continue;
            };
            let target = match kind {
                MergeArtifactKind::Backup { target }
                | MergeArtifactKind::Staging { target }
                | MergeArtifactKind::Control { target }
                | MergeArtifactKind::StateTemp { target } => target,
            };
            targets.insert(target.to_owned());
        }
        for target_name in targets {
            match recover_target_corpus(data_root, project_slug, &target_name) {
                Ok(recovered) => total.merge(recovered),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        project = project_slug,
                        target = %target_name,
                        "failed to recover target corpus during startup; continuing",
                    );
                },
            }
        }
    }
    Ok(total)
}

fn cleanup_merge_plan_artifacts(
    data_root: &std::path::Path,
    plan: &artifacts::corpus::MinimizationPlan,
) {
    let staging_path = data_root.join(plan.staging_corpus_dir().as_str());
    let control_path = data_root.join(plan.merge_control_file().as_str());
    if let Err(error) = remove_dir_safe(&staging_path) {
        tracing::warn!(%error, path = %staging_path.display(), "failed to clean merge staging dir");
    }
    if let Err(error) = remove_file_safe(&control_path) {
        tracing::warn!(
            %error,
            path = %control_path.display(),
            "failed to clean merge control file",
        );
    }
}

pub fn validate_and_swap_staging(
    data_root: &std::path::Path,
    plan: &artifacts::corpus::MinimizationPlan,
    merge_run_id: uuid::Uuid,
    target_name: &str,
) -> Result<SwapOutcome, crate::batch::BatchError> {
    crate::batch::verify_no_symlink_components(data_root, plan.source_corpus_dir().as_str())?;
    crate::batch::verify_no_symlink_components(data_root, plan.staging_corpus_dir().as_str())?;
    crate::batch::verify_no_symlink_components(data_root, plan.merge_control_file().as_str())?;

    let live_path = data_root.join(plan.source_corpus_dir().as_str());
    let staging_path = data_root.join(plan.staging_corpus_dir().as_str());
    let control_path = data_root.join(plan.merge_control_file().as_str());
    let Some(corpus_root) = live_path.parent() else {
        unreachable!("source corpus dir always has a corpus parent directory");
    };

    let staging_meta = match std::fs::symlink_metadata(&staging_path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            cleanup_merge_plan_artifacts(data_root, plan);
            return Ok(SwapOutcome::RejectedEmpty);
        },
        Err(source) => {
            return Err(crate::batch::BatchError::Io { context: "stat merge staging dir", source });
        },
    };
    if staging_meta.file_type().is_symlink() || !staging_meta.file_type().is_dir() {
        if let Err(error) = remove_file_safe(&control_path) {
            tracing::warn!(
                %error,
                path = %control_path.display(),
                "failed to clean merge control file after unsafe staging check",
            );
        }
        return Ok(SwapOutcome::RejectedUnsafe(format!(
            "merge staging path is not a regular directory: {}",
            staging_path.display(),
        )));
    }

    let mut staged_files = 0_usize;
    let mut staged_bytes = 0_u64;
    let mut entries = std::fs::read_dir(&staging_path).map_err(|source| {
        crate::batch::BatchError::Io { context: "read merge staging dir", source }
    })?;
    for _ in 0..crate::batch::DIR_ENTRIES_MAX {
        let Some(entry) = entries.next() else {
            break;
        };
        let entry = entry.map_err(|source| crate::batch::BatchError::Io {
            context: "read merge staging entry",
            source,
        })?;
        let file_type = entry.file_type().map_err(|source| crate::batch::BatchError::Io {
            context: "stat merge staging entry",
            source,
        })?;
        if file_type.is_symlink() || !file_type.is_file() {
            cleanup_merge_plan_artifacts(data_root, plan);
            return Ok(SwapOutcome::RejectedUnsafe(format!(
                "merge staging directory contained non-regular entry: {}",
                entry.path().display(),
            )));
        }
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let metadata = entry.metadata().map_err(|source| crate::batch::BatchError::Io {
            context: "stat merge staging entry size",
            source,
        })?;
        staged_files = staged_files.saturating_add(1);
        staged_bytes = staged_bytes.saturating_add(metadata.len());
    }
    match entries.next() {
        Some(Ok(_)) => {
            cleanup_merge_plan_artifacts(data_root, plan);
            return Ok(SwapOutcome::RejectedUnsafe(format!(
                "merge staging directory exceeded {} entry validation limit",
                crate::batch::DIR_ENTRIES_MAX,
            )));
        },
        Some(Err(source)) => {
            cleanup_merge_plan_artifacts(data_root, plan);
            return Err(crate::batch::BatchError::Io {
                context: "read merge staging entry",
                source,
            });
        },
        None => {},
    }

    let Some(staged_files) = std::num::NonZeroUsize::new(staged_files) else {
        cleanup_merge_plan_artifacts(data_root, plan);
        return Ok(SwapOutcome::RejectedEmpty);
    };

    let live_meta = match std::fs::symlink_metadata(&live_path) {
        Ok(meta) => meta,
        Err(source) => {
            cleanup_merge_plan_artifacts(data_root, plan);
            return Err(crate::batch::BatchError::Io { context: "stat live corpus dir", source });
        },
    };
    if live_meta.file_type().is_symlink() || !live_meta.file_type().is_dir() {
        cleanup_merge_plan_artifacts(data_root, plan);
        return Err(crate::batch::BatchError::UnsafePath(format!(
            "live corpus path is not a regular directory: {}",
            live_path.display(),
        )));
    }

    let backup_segment = format!("{BACKUP_DIR_PREFIX}{}-{target_name}", merge_run_id.simple());
    artifacts::layout::RelativePath::parse(&backup_segment).map_err(|error| {
        cleanup_merge_plan_artifacts(data_root, plan);
        crate::batch::BatchError::Layout(error)
    })?;
    let backup_path = corpus_root.join(&backup_segment);
    if std::fs::symlink_metadata(&backup_path).is_ok() {
        cleanup_merge_plan_artifacts(data_root, plan);
        return Err(crate::batch::BatchError::UnsafePath(format!(
            "corpus backup path already exists: {}",
            backup_path.display(),
        )));
    }

    assert_ne!(live_path, staging_path);
    assert_ne!(live_path, backup_path);
    assert_ne!(staging_path, backup_path);

    sync_dir_best_effort(&staging_path);
    if let Err(source) = std::fs::rename(&live_path, &backup_path) {
        cleanup_merge_plan_artifacts(data_root, plan);
        return Err(crate::batch::BatchError::Io {
            context: "move live corpus to backup during swap",
            source,
        });
    }

    if let Err(swap_err) = std::fs::rename(&staging_path, &live_path) {
        if let Err(rollback_err) = std::fs::rename(&backup_path, &live_path) {
            tracing::error!(
                %swap_err,
                %rollback_err,
                backup = %backup_path.display(),
                live = %live_path.display(),
                "corpus swap rollback failed; backup remains on disk for recovery",
            );
        } else {
            sync_dir_best_effort(corpus_root);
            cleanup_merge_plan_artifacts(data_root, plan);
        }
        return Err(crate::batch::BatchError::Io {
            context: "swap minimized corpus into place",
            source: swap_err,
        });
    }
    sync_dir_best_effort(corpus_root);

    if let Err(error) = remove_dir_safe(&backup_path) {
        tracing::warn!(
            %error,
            path = %backup_path.display(),
            "failed to remove corpus backup dir after swap",
        );
    }
    if let Err(error) = remove_file_safe(&control_path) {
        tracing::warn!(
            %error,
            path = %control_path.display(),
            "failed to remove merge control file after swap",
        );
    }

    Ok(SwapOutcome::Swapped { staged_files, staged_bytes })
}

fn format_job_state(state: &runner::JobState) -> String {
    match state {
        runner::JobState::Pending => "pending".to_owned(),
        runner::JobState::Blocked(block) => format!("blocked ({block})"),
        runner::JobState::Running => "running".to_owned(),
        runner::JobState::Succeeded => "succeeded".to_owned(),
        runner::JobState::Failed { exit_code: Some(code), reason } => {
            format!("failed (exit {code}): {reason}")
        },
        runner::JobState::Failed { exit_code: None, reason } => format!("failed: {reason}"),
        runner::JobState::TimedOut => "timed out".to_owned(),
        runner::JobState::Cancelled => "cancelled".to_owned(),
    }
}

fn format_triggers(triggers: &[artifacts::corpus::MinimizationTrigger]) -> String {
    assert_ne!(triggers, []);
    assert!(triggers.len() <= 3);
    let mut parts = Vec::with_capacity(triggers.len());
    for trigger in triggers {
        let label = match trigger {
            artifacts::corpus::MinimizationTrigger::RunsThreshold => "runs",
            artifacts::corpus::MinimizationTrigger::EntryCountThreshold => "entries",
            artifacts::corpus::MinimizationTrigger::ByteSizeThreshold => "bytes",
        };
        parts.push(label);
    }
    parts.join(", ")
}

pub async fn maybe_minimize_corpus<R: runner::Runner>(
    backend: &R,
    params: &MinimizationParams<'_>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<MinimizationOutcome, crate::batch::BatchError> {
    let spec = params.spec;
    assert_eq!(spec.kind, runner::RunKind::Fuzz);

    let recover_root = params.data_root.to_path_buf();
    let recover_project = spec.project_slug.clone();
    let recover_target = spec.target_name.clone();
    let recovery = tokio::task::spawn_blocking(move || {
        recover_target_corpus(&recover_root, &recover_project, &recover_target)
    })
    .await
    .map_err(|error| crate::batch::BatchError::Io {
        context: "join corpus recovery",
        source: std::io::Error::other(error),
    })??;
    if recovery.any_action() {
        logs.system(&format!(
            "recovered corpus state for `{}` (restored_backup={}, removed_staging={}, \
             removed_control={}, removed_backup={}, removed_temp={})",
            spec.target_name,
            recovery.restored_from_backup,
            recovery.removed_staging_dirs,
            recovery.removed_control_files,
            recovery.removed_backup_dirs,
            recovery.removed_temp_files,
        ))
        .await;
    }

    let layout = artifacts::layout::Layout::for_project(&spec.project_slug)
        .map_err(crate::batch::BatchError::Layout)?;
    let corpus_rel =
        layout.corpus_dir(&spec.target_name).map_err(crate::batch::BatchError::Layout)?;

    let scan_root = params.data_root.to_path_buf();
    let scan_rel = corpus_rel.as_str().to_owned();
    let state_project = spec.project_slug.clone();
    let state_target = spec.target_name.clone();
    let (pre_scan, state) = tokio::task::spawn_blocking(move || {
        crate::batch::verify_no_symlink_components(&scan_root, &scan_rel)?;
        let scan = crate::batch::scan_corpus_dir(&scan_root.join(&scan_rel))?;
        let state = load_minimization_state(&scan_root, &state_project, &state_target)?;
        Ok::<_, crate::batch::BatchError>((scan, state))
    })
    .await
    .map_err(|error| crate::batch::BatchError::Io {
        context: "join pre-fuzz corpus scan",
        source: std::io::Error::other(error),
    })??;

    if pre_scan.truncated {
        logs.system(&format!(
            "corpus for `{}` exceeded the {} entry scan limit (counted >= {} files, >= {} bytes); \
             planning minimization",
            spec.target_name,
            crate::batch::DIR_ENTRIES_MAX,
            pre_scan.files,
            pre_scan.total_bytes,
        ))
        .await;
    }

    let planned_entries = if pre_scan.truncated {
        u64::try_from(pre_scan.files.max(crate::batch::DIR_ENTRIES_MAX)).unwrap_or(u64::MAX)
    } else {
        u64::try_from(pre_scan.files).unwrap_or(u64::MAX)
    };
    let corpus_stats = artifacts::corpus::CorpusStats {
        project: spec.project_slug.clone(),
        target: spec.target_name.clone(),
        entry_count: planned_entries,
        total_bytes: pre_scan.total_bytes,
        runs_since_last_merge: state.runs_since_last_merge,
        last_minimized_at: state.last_minimized_at(),
    };
    let merge_run_id = derive_merge_run_id(spec.run_id);
    let merge_run_id_str = merge_run_id.simple().to_string();

    let decision = artifacts::corpus::plan_minimization(
        params.policy,
        &corpus_stats,
        params.now,
        &merge_run_id_str,
    )
    .map_err(|error| crate::batch::BatchError::InvalidSpec(error.to_string()))?;

    let plan = match decision {
        artifacts::corpus::MinimizationDecision::Skip(reason) => {
            return Ok(MinimizationOutcome::Skipped(reason));
        },
        artifacts::corpus::MinimizationDecision::Minimize(plan) => plan,
    };

    let Some(merge_deadline) =
        compute_merge_deadline(spec.deadline_seconds, params.budget.max_deadline_seconds)
    else {
        return Ok(MinimizationOutcome::SkippedSlotTooShort);
    };

    let cpu_millicores = spec.cpu_millicores.min(params.budget.max_cpu_millicores);
    let memory_mib = spec.memory_mib.min(params.budget.max_memory_mib);
    let mount = spec.data_mount_path.as_str();
    let merge_request = runner::CorpusMergeRequest {
        run_id: merge_run_id,
        project_slug: spec.project_slug.clone(),
        target_name: spec.target_name.clone(),
        image: spec.image.clone(),
        binary_path: params.binary_path.to_owned(),
        commit_ref: spec.commit_ref.clone(),
        cpu_millicores,
        memory_mib,
        deadline_seconds: merge_deadline,
        data_mount_path: spec.data_mount_path.clone(),
        source_corpus_path: format!("{mount}/{}", plan.source_corpus_dir()),
        staging_corpus_path: format!("{mount}/{}", plan.staging_corpus_dir()),
        merge_control_file: Some(format!("{mount}/{}", plan.merge_control_file())),
        budget: params.budget,
    };

    let merge_spec = match runner::build_merge_run_spec(&merge_request) {
        Ok(merge_spec) => merge_spec,
        Err(error) => {
            let reason = format!("cannot build corpus merge spec: {error}");
            logs.system(&format!(
                "skipping corpus minimization for `{}`: {reason}",
                spec.target_name,
            ))
            .await;
            return Ok(MinimizationOutcome::Failed { reason, elapsed: std::time::Duration::ZERO });
        },
    };

    let count_prefix = if pre_scan.truncated { ">=" } else { "" };
    let triggers_text = format_triggers(plan.reasons());
    logs.system(&format!(
        "minimizing corpus for `{}` ({count_prefix}{} files, {count_prefix}{} bytes; triggers: \
         {triggers_text}; cpu={}m, memory={}Mi, budget={}s)",
        spec.target_name,
        pre_scan.files,
        pre_scan.total_bytes,
        cpu_millicores,
        memory_mib,
        merge_deadline,
    ))
    .await;

    let merge_started = tokio::time::Instant::now();
    let outcome = match crate::batch::execute_merge_job(
        backend,
        &merge_spec,
        params.data_root,
        plan.staging_corpus_dir(),
        params.schedule,
        logs,
        stopper,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            let cleanup_root = params.data_root.to_path_buf();
            let cleanup_plan = plan.clone();
            if let Err(join_err) = tokio::task::spawn_blocking(move || {
                cleanup_merge_plan_artifacts(&cleanup_root, &cleanup_plan);
            })
            .await
            {
                tracing::warn!(%join_err, "corpus merge cleanup task failed");
            }
            let elapsed = merge_started.elapsed();
            let reason = format!("merge runner error: {error}");
            logs.system(&format!(
                "corpus minimization for `{}` failed ({reason}); keeping existing corpus",
                spec.target_name,
            ))
            .await;
            return Ok(MinimizationOutcome::Failed { reason, elapsed });
        },
    };
    let elapsed = merge_started.elapsed();

    if let Some(cause) = outcome.stopped_by {
        let cleanup_root = params.data_root.to_path_buf();
        let cleanup_plan = plan.clone();
        if let Err(join_err) = tokio::task::spawn_blocking(move || {
            cleanup_merge_plan_artifacts(&cleanup_root, &cleanup_plan);
        })
        .await
        {
            tracing::warn!(%join_err, "corpus merge cleanup task failed");
        }
        return Ok(MinimizationOutcome::Stopped(cause));
    }

    if outcome.state != runner::JobState::Succeeded {
        let cleanup_root = params.data_root.to_path_buf();
        let cleanup_plan = plan.clone();
        if let Err(join_err) = tokio::task::spawn_blocking(move || {
            cleanup_merge_plan_artifacts(&cleanup_root, &cleanup_plan);
        })
        .await
        {
            tracing::warn!(%join_err, "corpus merge cleanup task failed");
        }
        let reason = format!("merge job ended with {}", format_job_state(&outcome.state));
        logs.system(&format!(
            "corpus minimization for `{}` did not succeed ({reason}); keeping existing corpus",
            spec.target_name,
        ))
        .await;
        return Ok(MinimizationOutcome::Failed { reason, elapsed });
    }

    let swap_root = params.data_root.to_path_buf();
    let swap_plan = plan.clone();
    let swap_target = spec.target_name.clone();
    let swap = match tokio::task::spawn_blocking(move || {
        validate_and_swap_staging(&swap_root, &swap_plan, merge_run_id, &swap_target)
    })
    .await
    {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(error)) => {
            let reason = format!("corpus swap failed: {error}");
            logs.system(&format!(
                "corpus minimization for `{}` failed ({reason}); keeping existing corpus",
                spec.target_name,
            ))
            .await;
            return Ok(MinimizationOutcome::Failed { reason, elapsed });
        },
        Err(error) => {
            let reason = format!("corpus swap task failed: {error}");
            logs.system(&format!(
                "corpus minimization for `{}` failed ({reason}); keeping existing corpus",
                spec.target_name,
            ))
            .await;
            return Ok(MinimizationOutcome::Failed { reason, elapsed });
        },
    };

    match swap {
        SwapOutcome::Swapped { staged_files, staged_bytes } => {
            let save_root = params.data_root.to_path_buf();
            let save_project = spec.project_slug.clone();
            let save_target = spec.target_name.clone();
            let new_state = MinimizationState {
                runs_since_last_merge: 0,
                last_minimized_at_unix_seconds: Some(params.now.unix_timestamp()),
            };
            match tokio::task::spawn_blocking(move || {
                save_minimization_state(&save_root, &save_project, &save_target, new_state)
            })
            .await
            {
                Ok(Ok(())) => {},
                Ok(Err(error)) => {
                    tracing::warn!(%error, "failed to persist minimization state after swap");
                },
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "save minimization state task failed after swap",
                    );
                },
            }
            logs.system(&format!(
                "minimized corpus for `{}`: {count_prefix}{} -> {staged_files} files \
                 ({count_prefix}{} -> {staged_bytes} bytes) in {:.1}s",
                spec.target_name,
                pre_scan.files,
                pre_scan.total_bytes,
                elapsed.as_secs_f64(),
            ))
            .await;
            Ok(MinimizationOutcome::Minimized {
                before_files: pre_scan.files,
                before_bytes: pre_scan.total_bytes,
                before_truncated: pre_scan.truncated,
                after_files: staged_files,
                after_bytes: staged_bytes,
                elapsed,
                triggers: plan.reasons().to_vec(),
            })
        },
        SwapOutcome::RejectedEmpty => {
            let reason = "merge produced an empty corpus".to_owned();
            logs.system(&format!(
                "corpus minimization for `{}` rejected ({reason}); keeping existing corpus",
                spec.target_name,
            ))
            .await;
            Ok(MinimizationOutcome::Failed { reason, elapsed })
        },
        SwapOutcome::RejectedUnsafe(detail) => {
            logs.system(&format!(
                "corpus minimization for `{}` rejected ({detail}); keeping existing corpus",
                spec.target_name,
            ))
            .await;
            Ok(MinimizationOutcome::Failed { reason: detail, elapsed })
        },
    }
}

pub async fn maybe_minimize_corpus_on_runner(
    runner: &crate::batch::BatchRunner,
    params: &MinimizationParams<'_>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Result<MinimizationOutcome, crate::batch::BatchError> {
    match runner {
        crate::batch::BatchRunner::Kubernetes(client) => {
            maybe_minimize_corpus(client, params, logs, stopper).await
        },
        crate::batch::BatchRunner::Podman(podman) => {
            maybe_minimize_corpus(podman, params, logs, stopper).await
        },
        crate::batch::BatchRunner::Local(local) => {
            maybe_minimize_corpus(local, params, logs, stopper).await
        },
    }
}

#[cfg(test)]
mod tests {
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("garimpo-corpus-merge-{label}-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    enum MockMergeBehavior {
        WriteMinimal { files: Vec<(String, Vec<u8>)>, write_control: bool },
        PartialThenFail { partial_files: Vec<(String, Vec<u8>)>, exit_code: i32 },
        EmptySuccess,
        SymlinkInStaging,
        HangUntilCancelled,
    }

    struct MockMergeRunner {
        data_root: std::path::PathBuf,
        behavior: std::sync::Mutex<Option<MockMergeBehavior>>,
        submitted: std::sync::Mutex<Vec<runner::RunSpec>>,
        cancelled: std::sync::atomic::AtomicBool,
        state: std::sync::Mutex<runner::JobState>,
    }

    impl MockMergeRunner {
        fn new(data_root: std::path::PathBuf, behavior: MockMergeBehavior) -> Self {
            Self {
                data_root,
                behavior: std::sync::Mutex::new(Some(behavior)),
                submitted: std::sync::Mutex::new(Vec::new()),
                cancelled: std::sync::atomic::AtomicBool::new(false),
                state: std::sync::Mutex::new(runner::JobState::Running),
            }
        }

        fn submitted_specs(&self) -> Vec<runner::RunSpec> {
            self.submitted.lock().unwrap().clone()
        }

        fn was_cancelled(&self) -> bool {
            self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl runner::Runner for MockMergeRunner {
        fn submit<'life0, 'life1, 'async_trait>(
            &'life0 self,
            spec: &'life1 runner::RunSpec,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<runner::JobHandle, runner::RunnerError>>
                    + Send
                    + 'async_trait,
            >,
        >
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            let spec_owned = spec.clone();
            let handle = runner::JobHandle::for_run(spec.run_id);
            Box::pin(async move {
                self.submitted.lock().unwrap().push(spec_owned.clone());
                let parsed = runner::parse_merge_spec_paths(&spec_owned)
                    .expect("merge runner must receive canonical build_merge_run_spec RunSpec");
                let staging_dir = self.data_root.join(&parsed.staging_rel);
                let control_file = parsed.control_rel.map(|rel| self.data_root.join(rel));

                let behavior = self.behavior.lock().unwrap().take();
                let final_state = match behavior {
                    Some(MockMergeBehavior::WriteMinimal { files, write_control }) => {
                        for (name, bytes) in files {
                            std::fs::write(staging_dir.join(name), bytes).unwrap();
                        }
                        if write_control && let Some(cf) = control_file {
                            std::fs::write(cf, b"1\n0\nfile0\nSTARTED 0 4\nDONE 0 1 2\n").unwrap();
                        }
                        runner::JobState::Succeeded
                    },
                    Some(MockMergeBehavior::PartialThenFail { partial_files, exit_code }) => {
                        for (name, bytes) in partial_files {
                            std::fs::write(staging_dir.join(name), bytes).unwrap();
                        }
                        if let Some(cf) = control_file {
                            std::fs::write(cf, b"10\n0\nSTARTED 0 4\n").unwrap();
                        }
                        runner::JobState::Failed {
                            exit_code: Some(exit_code),
                            reason: format!("exited with status {exit_code}"),
                        }
                    },
                    Some(MockMergeBehavior::EmptySuccess) => {
                        if let Some(cf) = control_file {
                            std::fs::write(cf, b"0\n0\n").unwrap();
                        }
                        runner::JobState::Succeeded
                    },
                    Some(MockMergeBehavior::SymlinkInStaging) => {
                        #[cfg(unix)]
                        {
                            std::os::unix::fs::symlink("/etc/passwd", staging_dir.join("bad-link"))
                                .unwrap();
                        }
                        std::fs::write(staging_dir.join("good"), b"ok").unwrap();
                        runner::JobState::Succeeded
                    },
                    Some(MockMergeBehavior::HangUntilCancelled) => runner::JobState::Running,
                    None => runner::JobState::Succeeded,
                };
                *self.state.lock().unwrap() = final_state;
                Ok(handle)
            })
        }

        fn poll<'life0, 'life1, 'async_trait>(
            &'life0 self,
            _handle: &'life1 runner::JobHandle,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<runner::JobState, runner::RunnerError>>
                    + Send
                    + 'async_trait,
            >,
        >
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { Ok(self.state.lock().unwrap().clone()) })
        }

        fn cancel<'life0, 'life1, 'async_trait>(
            &'life0 self,
            _handle: &'life1 runner::JobHandle,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<(), runner::RunnerError>>
                    + Send
                    + 'async_trait,
            >,
        >
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                self.cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
                *self.state.lock().unwrap() = runner::JobState::Cancelled;
                Ok(())
            })
        }

        fn read_logs<'life0, 'life1, 'async_trait>(
            &'life0 self,
            _handle: &'life1 runner::JobHandle,
            offset: u64,
            _max_bytes: usize,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<runner::LogChunk, runner::RunnerError>>
                    + Send
                    + 'async_trait,
            >,
        >
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                Ok(runner::LogChunk { bytes: Vec::new(), next_offset: offset, complete: true })
            })
        }
    }

    fn sample_fuzz_spec(project: &str, target: &str, deadline_seconds: u32) -> runner::RunSpec {
        runner::RunSpec {
            run_id: uuid::Uuid::new_v4(),
            project_slug: project.to_owned(),
            target_name: target.to_owned(),
            kind: runner::RunKind::Fuzz,
            image: format!("ghcr.io/lorenzolfm/{project}-fuzz:main"),
            command: vec!["garimpo-job-run".to_owned(), format!("/targets/{target}")],
            args: vec!["-max_len=8192".to_owned()],
            env: std::collections::BTreeMap::new(),
            commit_ref: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            cpu_millicores: std::num::NonZeroU32::new(1_000).unwrap(),
            memory_mib: std::num::NonZeroU32::new(1_024).unwrap(),
            deadline_seconds: std::num::NonZeroU32::new(deadline_seconds).unwrap(),
            data_mount_path: "/data".to_owned(),
            seed_corpus_dir: None,
            dictionary: None,
        }
    }

    fn test_stopper() -> crate::process::Stopper {
        crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_secs(600),
            tokio::spawn(std::future::pending()),
        )
    }

    fn populate_corpus(dir: &std::path::Path, count: usize, payload: &[u8]) {
        std::fs::create_dir_all(dir).unwrap();
        for index in 0..count {
            std::fs::write(dir.join(format!("seed-{index:06}")), payload).unwrap();
        }
    }

    fn list_regular_names(dir: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort();
        names
    }

    fn list_dot_entries(dir: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".merge-"))
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn minimizes_corpus_over_threshold_swaps_and_enforces_cooldown() {
        let temp = TempDir::new("over-threshold");
        let corpus_dir = temp.path().join("projects/elo/corpus/cbor_reader");
        populate_corpus(&corpus_dir, 12, b"redundant-seed-payload");

        let policy =
            artifacts::corpus::MinimizationPolicy::new(10, 10, 64 * 1024 * 1024, 86_400).unwrap();
        let spec = sample_fuzz_spec("elo", "cbor_reader", 375);
        let budget = runner::ResourceBudget {
            max_cpu_millicores: std::num::NonZeroU32::new(2_000).unwrap(),
            max_memory_mib: std::num::NonZeroU32::new(2_048).unwrap(),
            ..runner::ResourceBudget::default()
        };
        let mock = MockMergeRunner::new(
            temp.path().to_path_buf(),
            MockMergeBehavior::WriteMinimal {
                files: vec![
                    ("min-1".to_owned(), b"keep-1".to_vec()),
                    ("min-2".to_owned(), b"keep-2".to_vec()),
                ],
                write_control: true,
            },
        );
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let now = time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap();

        let params = crate::corpus_merge::MinimizationParams {
            spec: &spec,
            binary_path: "/targets/cbor_reader",
            data_root: temp.path(),
            schedule: crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
            budget,
            policy,
            now,
        };
        let outcome =
            crate::corpus_merge::maybe_minimize_corpus(&mock, &params, &logs, &mut stopper)
                .await
                .unwrap();

        match outcome {
            crate::corpus_merge::MinimizationOutcome::Minimized {
                before_files,
                before_truncated,
                after_files,
                after_bytes,
                triggers,
                ..
            } => {
                assert_eq!(before_files, 12);
                assert!(!before_truncated);
                assert_eq!(after_files.get(), 2);
                assert_eq!(after_bytes, 12);
                assert_eq!(
                    triggers,
                    vec![artifacts::corpus::MinimizationTrigger::EntryCountThreshold]
                );
            },
            other => panic!("expected Minimized, got {other:?}"),
        }

        let submitted = mock.submitted_specs();
        assert_eq!(submitted.len(), 1);
        assert_ne!(submitted[0].run_id, spec.run_id);
        assert_eq!(submitted[0].command, vec!["/targets/cbor_reader"]);
        assert_eq!(submitted[0].args[0], "-merge=1");
        assert_eq!(submitted[0].cpu_millicores.get(), 1_000);
        assert_eq!(submitted[0].memory_mib.get(), 1_024);
        assert_eq!(submitted[0].deadline_seconds.get(), 250);

        assert_eq!(list_regular_names(&corpus_dir), vec!["min-1", "min-2"]);
        let corpus_root = temp.path().join("projects/elo/corpus");
        assert_eq!(list_dot_entries(&corpus_root), Vec::<String>::new());

        let state = crate::corpus_merge::load_minimization_state(temp.path(), "elo", "cbor_reader")
            .unwrap();
        assert_eq!(state.runs_since_last_merge, 0);
        assert_eq!(state.last_minimized_at_unix_seconds, Some(now.unix_timestamp()));

        populate_corpus(&corpus_dir, 15, b"grow-again");
        let mock2 =
            MockMergeRunner::new(temp.path().to_path_buf(), MockMergeBehavior::EmptySuccess);
        let later = now + time::Duration::seconds(3_600);
        let params2 = crate::corpus_merge::MinimizationParams { now: later, ..params };
        let outcome2 =
            crate::corpus_merge::maybe_minimize_corpus(&mock2, &params2, &logs, &mut stopper)
                .await
                .unwrap();
        assert!(matches!(
            outcome2,
            crate::corpus_merge::MinimizationOutcome::Skipped(
                artifacts::corpus::SkipReason::CooldownActive { .. }
            )
        ));
        assert_eq!(mock2.submitted_specs(), Vec::<runner::RunSpec>::new());
    }

    #[tokio::test]
    async fn recovers_corpus_already_over_100k_entries_without_failing_scan() {
        let temp = TempDir::new("over-100k");
        let corpus_dir = temp.path().join("projects/garimpo/corpus/garimpo_toml");
        let total = crate::batch::DIR_ENTRIES_MAX + 5;
        populate_corpus(&corpus_dir, total, b"x");

        let pre_scan = crate::batch::scan_corpus_dir(&corpus_dir).unwrap();
        assert!(pre_scan.truncated);
        assert_eq!(pre_scan.files, crate::batch::DIR_ENTRIES_MAX);

        let spec = sample_fuzz_spec("garimpo", "garimpo_toml", 375);
        let mock = MockMergeRunner::new(
            temp.path().to_path_buf(),
            MockMergeBehavior::WriteMinimal {
                files: vec![
                    ("edge-1".to_owned(), b"toml-1".to_vec()),
                    ("edge-2".to_owned(), b"toml-2".to_vec()),
                    ("edge-3".to_owned(), b"toml-3".to_vec()),
                ],
                write_control: true,
            },
        );
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let params = crate::corpus_merge::MinimizationParams {
            spec: &spec,
            binary_path: "/targets/garimpo_toml",
            data_root: temp.path(),
            schedule: crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
            budget: runner::ResourceBudget::default(),
            policy: artifacts::corpus::MinimizationPolicy::default(),
            now: time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap(),
        };
        let outcome =
            crate::corpus_merge::maybe_minimize_corpus(&mock, &params, &logs, &mut stopper)
                .await
                .unwrap();

        match outcome {
            crate::corpus_merge::MinimizationOutcome::Minimized {
                before_files,
                before_truncated,
                after_files,
                ..
            } => {
                assert_eq!(before_files, crate::batch::DIR_ENTRIES_MAX);
                assert!(before_truncated);
                assert_eq!(after_files.get(), 3);
            },
            other => panic!("expected Minimized for >100k corpus, got {other:?}"),
        }

        let post_scan = crate::batch::scan_corpus_dir(&corpus_dir).unwrap();
        assert!(!post_scan.truncated);
        assert_eq!(post_scan.files, 3);
        assert_eq!(list_regular_names(&corpus_dir), vec!["edge-1", "edge-2", "edge-3"]);
        assert_eq!(
            list_dot_entries(&temp.path().join("projects/garimpo/corpus")),
            Vec::<String>::new(),
        );
    }

    #[tokio::test]
    async fn merge_failing_halfway_keeps_existing_corpus_and_cleans_staging() {
        let temp = TempDir::new("halfway-fail");
        let corpus_dir = temp.path().join("projects/garimpo/corpus/garimpo_toml");
        populate_corpus(&corpus_dir, 12, b"original-seed");

        let policy =
            artifacts::corpus::MinimizationPolicy::new(10, 10, 64 * 1024 * 1024, 86_400).unwrap();
        let spec = sample_fuzz_spec("garimpo", "garimpo_toml", 300);
        let mock = MockMergeRunner::new(
            temp.path().to_path_buf(),
            MockMergeBehavior::PartialThenFail {
                partial_files: vec![("partial-1".to_owned(), b"half-done".to_vec())],
                exit_code: 137,
            },
        );
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let params = crate::corpus_merge::MinimizationParams {
            spec: &spec,
            binary_path: "/targets/garimpo_toml",
            data_root: temp.path(),
            schedule: crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
            budget: runner::ResourceBudget::default(),
            policy,
            now: time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap(),
        };

        let outcome =
            crate::corpus_merge::maybe_minimize_corpus(&mock, &params, &logs, &mut stopper)
                .await
                .unwrap();
        assert!(matches!(outcome, crate::corpus_merge::MinimizationOutcome::Failed { .. }));

        assert_eq!(list_regular_names(&corpus_dir).len(), 12);
        assert_eq!(std::fs::read(corpus_dir.join("seed-000000")).unwrap(), b"original-seed");
        assert_eq!(
            list_dot_entries(&temp.path().join("projects/garimpo/corpus")),
            Vec::<String>::new(),
        );

        let state =
            crate::corpus_merge::load_minimization_state(temp.path(), "garimpo", "garimpo_toml")
                .unwrap();
        assert_eq!(state.last_minimized_at_unix_seconds, None);
    }

    #[tokio::test]
    async fn empty_merge_result_never_replaces_existing_corpus() {
        let temp = TempDir::new("empty-result");
        let corpus_dir = temp.path().join("projects/garimpo/corpus/mcp_jsonrpc");
        populate_corpus(&corpus_dir, 12, b"good-seed");

        let policy =
            artifacts::corpus::MinimizationPolicy::new(10, 10, 64 * 1024 * 1024, 86_400).unwrap();
        let spec = sample_fuzz_spec("garimpo", "mcp_jsonrpc", 300);
        let mock = MockMergeRunner::new(temp.path().to_path_buf(), MockMergeBehavior::EmptySuccess);
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let params = crate::corpus_merge::MinimizationParams {
            spec: &spec,
            binary_path: "/targets/mcp_jsonrpc",
            data_root: temp.path(),
            schedule: crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
            budget: runner::ResourceBudget::default(),
            policy,
            now: time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap(),
        };

        let outcome =
            crate::corpus_merge::maybe_minimize_corpus(&mock, &params, &logs, &mut stopper)
                .await
                .unwrap();
        match outcome {
            crate::corpus_merge::MinimizationOutcome::Failed { reason, .. } => {
                assert!(reason.contains("empty"), "{reason}");
            },
            other => panic!("expected Failed on empty merge, got {other:?}"),
        }

        assert_eq!(list_regular_names(&corpus_dir).len(), 12);
        assert_eq!(
            list_dot_entries(&temp.path().join("projects/garimpo/corpus")),
            Vec::<String>::new(),
        );
    }

    #[tokio::test]
    async fn unsafe_symlink_in_staging_is_rejected_without_touching_live_corpus() {
        let temp = TempDir::new("unsafe-staging");
        let corpus_dir = temp.path().join("projects/garimpo/corpus/mcp_jsonrpc");
        populate_corpus(&corpus_dir, 12, b"good-seed");

        let policy =
            artifacts::corpus::MinimizationPolicy::new(10, 10, 64 * 1024 * 1024, 86_400).unwrap();
        let spec = sample_fuzz_spec("garimpo", "mcp_jsonrpc", 300);
        let mock =
            MockMergeRunner::new(temp.path().to_path_buf(), MockMergeBehavior::SymlinkInStaging);
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let params = crate::corpus_merge::MinimizationParams {
            spec: &spec,
            binary_path: "/targets/mcp_jsonrpc",
            data_root: temp.path(),
            schedule: crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
            budget: runner::ResourceBudget::default(),
            policy,
            now: time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap(),
        };

        let outcome =
            crate::corpus_merge::maybe_minimize_corpus(&mock, &params, &logs, &mut stopper)
                .await
                .unwrap();
        assert!(matches!(outcome, crate::corpus_merge::MinimizationOutcome::Failed { .. }));
        assert_eq!(list_regular_names(&corpus_dir).len(), 12);
        assert_eq!(
            list_dot_entries(&temp.path().join("projects/garimpo/corpus")),
            Vec::<String>::new(),
        );
    }

    #[tokio::test(start_paused = true)]
    async fn merge_timeout_at_sub_deadline_cancels_cleanly_and_leaves_corpus_intact() {
        let temp = TempDir::new("merge-timeout");
        let corpus_dir = temp.path().join("projects/garimpo/corpus/garimpo_toml");
        populate_corpus(&corpus_dir, 12, b"still-good");

        let policy =
            artifacts::corpus::MinimizationPolicy::new(10, 10, 64 * 1024 * 1024, 86_400).unwrap();
        let spec = sample_fuzz_spec("garimpo", "garimpo_toml", 9);
        let mock =
            MockMergeRunner::new(temp.path().to_path_buf(), MockMergeBehavior::HangUntilCancelled);
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let params = crate::corpus_merge::MinimizationParams {
            spec: &spec,
            binary_path: "/targets/garimpo_toml",
            data_root: temp.path(),
            schedule: crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(50)),
            budget: runner::ResourceBudget::default(),
            policy,
            now: time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap(),
        };

        let outcome =
            crate::corpus_merge::maybe_minimize_corpus(&mock, &params, &logs, &mut stopper)
                .await
                .unwrap();
        match outcome {
            crate::corpus_merge::MinimizationOutcome::Failed { reason, .. } => {
                assert!(reason.contains("timed out"), "{reason}");
            },
            other => panic!("expected Failed(timed out), got {other:?}"),
        }
        assert!(mock.was_cancelled());
        assert_eq!(list_regular_names(&corpus_dir).len(), 12);
        assert_eq!(
            list_dot_entries(&temp.path().join("projects/garimpo/corpus")),
            Vec::<String>::new(),
        );
    }

    #[test]
    fn recovery_handles_restart_between_merge_and_swap_and_mid_swap_and_post_swap() {
        let temp = TempDir::new("restart-recovery");
        let corpus_root = temp.path().join("projects/garimpo/corpus");
        let id = uuid::Uuid::new_v4().simple().to_string();

        let live_a = corpus_root.join("garimpo_toml");
        let staging_a = corpus_root.join(format!(".merge-{id}-garimpo_toml"));
        let control_a = corpus_root.join(format!(".merge-{id}-garimpo_toml.control"));
        populate_corpus(&live_a, 5, b"live-a");
        populate_corpus(&staging_a, 2, b"staged-a");
        std::fs::write(&control_a, b"control").unwrap();

        let live_b = corpus_root.join("github_webhook");
        let backup_b = corpus_root.join(format!(".merge-backup-{id}-github_webhook"));
        let staging_b = corpus_root.join(format!(".merge-{id}-github_webhook"));
        let control_b = corpus_root.join(format!(".merge-{id}-github_webhook.control"));
        populate_corpus(&backup_b, 4, b"backup-b");
        populate_corpus(&staging_b, 2, b"staged-b");
        std::fs::write(&control_b, b"control").unwrap();

        let live_c = corpus_root.join("mcp_jsonrpc");
        let backup_c = corpus_root.join(format!(".merge-backup-{id}-mcp_jsonrpc"));
        std::fs::create_dir_all(&live_c).unwrap();
        populate_corpus(&backup_c, 3, b"backup-c");

        let live_d = corpus_root.join("nix_cache_path");
        let backup_d = corpus_root.join(format!(".merge-backup-{id}-nix_cache_path"));
        populate_corpus(&live_d, 2, b"new-minimized-d");
        populate_corpus(&backup_d, 9, b"old-d");

        let report = crate::corpus_merge::recover_all_corpora(temp.path()).unwrap();
        assert_eq!(report.restored_from_backup, 2);
        assert_eq!(report.removed_staging_dirs, 2);
        assert_eq!(report.removed_control_files, 2);
        assert_eq!(report.removed_backup_dirs, 1);

        assert_eq!(list_regular_names(&live_a).len(), 5);
        assert_eq!(std::fs::read(live_a.join("seed-000000")).unwrap(), b"live-a");

        assert_eq!(list_regular_names(&live_b).len(), 4);
        assert_eq!(std::fs::read(live_b.join("seed-000000")).unwrap(), b"backup-b");

        assert_eq!(list_regular_names(&live_c).len(), 3);
        assert_eq!(std::fs::read(live_c.join("seed-000000")).unwrap(), b"backup-c");

        assert_eq!(list_regular_names(&live_d).len(), 2);
        assert_eq!(std::fs::read(live_d.join("seed-000000")).unwrap(), b"new-minimized-d");

        assert_eq!(list_dot_entries(&corpus_root), Vec::<String>::new());
    }

    #[test]
    fn recovery_does_not_confuse_suffix_matching_target_names() {
        let temp = TempDir::new("suffix-targets");
        let corpus_root = temp.path().join("projects/other/corpus");
        let id = uuid::Uuid::new_v4().simple().to_string();
        let staging_other = corpus_root.join(format!(".merge-{id}-bar-foo"));
        let staging_foo = corpus_root.join(format!(".merge-{id}-foo"));
        populate_corpus(&corpus_root.join("foo"), 2, b"foo");
        populate_corpus(&staging_other, 1, b"bar-foo");
        populate_corpus(&staging_foo, 1, b"foo");

        let report =
            crate::corpus_merge::recover_target_corpus(temp.path(), "other", "foo").unwrap();
        assert_eq!(report.removed_staging_dirs, 1);
        assert!(!staging_foo.exists());
        assert!(staging_other.exists());
    }

    #[test]
    fn merge_budget_fits_slot_and_worker_limits() {
        let nz = |v| std::num::NonZeroU32::new(v).unwrap();
        assert_eq!(crate::corpus_merge::compute_merge_deadline(nz(1), nz(1_800)), None);
        assert_eq!(crate::corpus_merge::compute_merge_deadline(nz(2), nz(1_800)), Some(nz(1)));
        assert_eq!(crate::corpus_merge::compute_merge_deadline(nz(375), nz(1_800)), Some(nz(250)));
        assert_eq!(
            crate::corpus_merge::compute_merge_deadline(nz(3_600), nz(1_800)),
            Some(nz(1_800))
        );
        assert_eq!(crate::corpus_merge::compute_merge_deadline(nz(3_600), nz(900)), Some(nz(900)));
        assert_eq!(
            crate::corpus_merge::remaining_fuzz_deadline(
                nz(375),
                std::time::Duration::from_secs(40)
            ),
            nz(335),
        );
        assert_eq!(
            crate::corpus_merge::remaining_fuzz_deadline(
                nz(375),
                std::time::Duration::from_secs(500)
            ),
            nz(1),
        );
    }

    #[tokio::test]
    async fn runs_threshold_triggers_minimization_and_shutdown_cleans_up_staging() {
        let temp = TempDir::new("runs-and-shutdown");
        let corpus_dir = temp.path().join("projects/myproj/corpus/parser");
        populate_corpus(&corpus_dir, 4, b"seed");

        for _ in 0..10 {
            crate::corpus_merge::record_completed_fuzz_run(temp.path(), "myproj", "parser")
                .unwrap();
        }
        let state =
            crate::corpus_merge::load_minimization_state(temp.path(), "myproj", "parser").unwrap();
        assert_eq!(state.runs_since_last_merge, 10);

        let spec = sample_fuzz_spec("myproj", "parser", 60);
        let mock =
            MockMergeRunner::new(temp.path().to_path_buf(), MockMergeBehavior::HangUntilCancelled);
        let (logs, _rx) = crate::upload::channel();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let mut stopper = crate::process::Stopper::new(
            shutdown.clone(),
            std::time::Duration::from_secs(600),
            tokio::spawn(std::future::pending()),
        );
        shutdown.cancel();

        let params = crate::corpus_merge::MinimizationParams {
            spec: &spec,
            binary_path: "/targets/parser",
            data_root: temp.path(),
            schedule: crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
            budget: runner::ResourceBudget::default(),
            policy: artifacts::corpus::MinimizationPolicy::default(),
            now: time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap(),
        };
        let outcome =
            crate::corpus_merge::maybe_minimize_corpus(&mock, &params, &logs, &mut stopper)
                .await
                .unwrap();
        assert_eq!(
            outcome,
            crate::corpus_merge::MinimizationOutcome::Stopped(crate::process::StopCause::Shutdown),
        );
        assert_eq!(list_regular_names(&corpus_dir).len(), 4);
        assert_eq!(
            list_dot_entries(&temp.path().join("projects/myproj/corpus")),
            Vec::<String>::new(),
        );
    }

    #[tokio::test]
    async fn corpus_locks_serialize_same_target_without_blocking_other_targets() {
        let locks = crate::corpus_merge::CorpusLocks::default();
        let lock_a1 = locks.for_target("proj", "target_a");
        let lock_a2 = locks.for_target("proj", "target_a");
        let lock_b = locks.for_target("proj", "target_b");

        let guard_a = lock_a1.lock().await;
        assert!(lock_a2.try_lock().is_err());
        let guard_b = lock_b.try_lock().unwrap();
        drop(guard_b);
        drop(guard_a);
        assert!(lock_a2.try_lock().is_ok());
    }

    #[tokio::test]
    async fn fuzz_run_after_minimization_keeps_newly_discovered_inputs() {
        let temp = TempDir::new("merge-then-fuzz");
        let corpus_dir = temp.path().join("projects/garimpo/corpus/cbor_reader");
        populate_corpus(&corpus_dir, 12, b"redundant");

        let policy =
            artifacts::corpus::MinimizationPolicy::new(10, 10, 64 * 1024 * 1024, 86_400).unwrap();
        let spec = sample_fuzz_spec("garimpo", "cbor_reader", 300);
        let mock = MockMergeRunner::new(
            temp.path().to_path_buf(),
            MockMergeBehavior::WriteMinimal {
                files: vec![
                    ("min-a".to_owned(), b"seed-a".to_vec()),
                    ("min-b".to_owned(), b"seed-b".to_vec()),
                ],
                write_control: true,
            },
        );
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = test_stopper();
        let params = crate::corpus_merge::MinimizationParams {
            spec: &spec,
            binary_path: "/targets/cbor_reader",
            data_root: temp.path(),
            schedule: crate::batch::PollSchedule::fixed(std::time::Duration::from_millis(5)),
            budget: runner::ResourceBudget::default(),
            policy,
            now: time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap(),
        };
        let outcome =
            crate::corpus_merge::maybe_minimize_corpus(&mock, &params, &logs, &mut stopper)
                .await
                .unwrap();
        assert!(matches!(
            outcome,
            crate::corpus_merge::MinimizationOutcome::Minimized { after_files, .. }
                if after_files.get() == 2
        ));

        std::fs::write(corpus_dir.join("discovered-by-fuzz"), b"brand-new-edge").unwrap();
        let state =
            crate::corpus_merge::record_completed_fuzz_run(temp.path(), "garimpo", "cbor_reader")
                .unwrap();
        assert_eq!(state.runs_since_last_merge, 1);

        let scan = crate::batch::scan_corpus_dir(&corpus_dir).unwrap();
        assert!(!scan.truncated);
        assert_eq!(scan.files, 3);
        assert_eq!(list_regular_names(&corpus_dir), vec!["discovered-by-fuzz", "min-a", "min-b"],);
    }

    #[test]
    fn save_state_handles_max_length_target_and_recovery_cleans_stale_temp() {
        let temp = TempDir::new("max-len-state");
        let max_target_len = artifacts::layout::SEGMENT_BYTES_MAX
            - crate::corpus_merge::STATE_FILE_PREFIX.len()
            - crate::corpus_merge::STATE_FILE_SUFFIX.len();
        let long_target = "t".repeat(max_target_len);
        let state = crate::corpus_merge::MinimizationState {
            runs_since_last_merge: 7,
            last_minimized_at_unix_seconds: Some(1_767_000_000),
        };
        crate::corpus_merge::save_minimization_state(temp.path(), "proj", &long_target, state)
            .unwrap();
        let loaded =
            crate::corpus_merge::load_minimization_state(temp.path(), "proj", &long_target)
                .unwrap();
        assert_eq!(loaded, state);

        let corpus_root = temp.path().join("projects/proj/corpus");
        let stale_tmp = corpus_root.join(format!(
            "{}{long_target}{}",
            crate::corpus_merge::STATE_FILE_PREFIX,
            crate::corpus_merge::STATE_TMP_SUFFIX,
        ));
        std::fs::write(&stale_tmp, b"partial-write").unwrap();

        let report = crate::corpus_merge::recover_all_corpora(temp.path()).unwrap();
        assert_eq!(report.removed_temp_files, 1);
        assert!(!stale_tmp.exists());
    }

    #[test]
    fn recover_all_corpora_ignores_malformed_artifacts_and_continues_other_targets() {
        let temp = TempDir::new("malformed-recovery");
        let corpus_root = temp.path().join("projects/garimpo/corpus");
        let id = uuid::Uuid::new_v4().simple().to_string();
        let malformed = corpus_root.join(format!(".merge-{id}--bad-leading-dash"));
        let valid_staging = corpus_root.join(format!(".merge-{id}-valid_target"));
        populate_corpus(&corpus_root.join("valid_target"), 2, b"keep");
        populate_corpus(&malformed, 1, b"ignored");
        populate_corpus(&valid_staging, 1, b"clean-me");

        let report = crate::corpus_merge::recover_all_corpora(temp.path()).unwrap();
        assert_eq!(report.removed_staging_dirs, 1);
        assert!(!valid_staging.exists());
        assert!(malformed.exists());
    }

    #[test]
    fn recovery_prefers_newest_backup_by_mtime() {
        let temp = TempDir::new("newest-backup");
        let corpus_root = temp.path().join("projects/garimpo/corpus");
        let older_backup =
            corpus_root.join(".merge-backup-00000000000000000000000000000001-target_a");
        let newer_backup =
            corpus_root.join(".merge-backup-ffffffffffffffffffffffffffffffff-target_a");
        populate_corpus(&older_backup, 1, b"older-data");
        std::thread::sleep(std::time::Duration::from_millis(25));
        populate_corpus(&newer_backup, 1, b"newer-data");

        let report =
            crate::corpus_merge::recover_target_corpus(temp.path(), "garimpo", "target_a").unwrap();
        assert_eq!(report.restored_from_backup, 1);
        assert_eq!(report.removed_backup_dirs, 1);
        let live = corpus_root.join("target_a");
        assert_eq!(std::fs::read(live.join("seed-000000")).unwrap(), b"newer-data");
        assert_eq!(list_dot_entries(&corpus_root), Vec::<String>::new());
    }

    #[test]
    fn validate_and_swap_staging_rejects_entries_over_scan_limit() {
        let temp = TempDir::new("staging-over-limit");
        let live_dir = temp.path().join("projects/garimpo/corpus/garimpo_toml");
        populate_corpus(&live_dir, 2, b"existing-live");

        let merge_run_id = uuid::Uuid::new_v4();
        let merge_id_str = merge_run_id.simple().to_string();
        let stats = artifacts::corpus::CorpusStats {
            project: "garimpo".to_owned(),
            target: "garimpo_toml".to_owned(),
            entry_count: 100_000,
            total_bytes: 1_000_000,
            runs_since_last_merge: 10,
            last_minimized_at: None,
        };
        let policy = artifacts::corpus::MinimizationPolicy::default();
        let now = time::OffsetDateTime::from_unix_timestamp(1_767_000_000).unwrap();
        let artifacts::corpus::MinimizationDecision::Minimize(plan) =
            artifacts::corpus::plan_minimization(policy, &stats, now, &merge_id_str).unwrap()
        else {
            panic!("expected Minimize plan");
        };

        let staging_dir = temp.path().join(plan.staging_corpus_dir().as_str());
        populate_corpus(&staging_dir, crate::batch::DIR_ENTRIES_MAX + 1, b"s");
        let control_path = temp.path().join(plan.merge_control_file().as_str());
        std::fs::write(&control_path, b"ctrl").unwrap();

        let outcome = crate::corpus_merge::validate_and_swap_staging(
            temp.path(),
            &plan,
            merge_run_id,
            "garimpo_toml",
        )
        .unwrap();
        assert!(matches!(outcome, crate::corpus_merge::SwapOutcome::RejectedUnsafe(_)));
        assert_eq!(list_regular_names(&live_dir).len(), 2);
        assert_eq!(std::fs::read(live_dir.join("seed-000000")).unwrap(), b"existing-live");
        assert!(!staging_dir.exists());
        assert!(!control_path.exists());
    }
}
