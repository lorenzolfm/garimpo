use std::io::Read as _;

pub const MUTATION_DIFF_JOB_NAME: &str = "mutation-diff";
pub const PROJECT_CONFIG_FILE_NAME: &str = "garimpo.toml";
pub const DIFF_FILE_NAME: &str = "changes.diff";
pub const STAGED_SRC_DIR_NAME: &str = "src";
pub const DIFF_BYTES_MAX: usize = 16 * 1024 * 1024;
pub const CHANGED_FILES_BYTES_MAX: usize = 4 * 1024 * 1024;
pub const WORKSPACE_MANIFEST_BYTES_MAX: usize = 262_144;
pub const WORKSPACE_MEMBERS_MAX: usize = 256;
pub const WORKSPACE_DIR_ENTRIES_MAX: usize = 4_096;
pub const STAGED_FILES_MAX: usize = 100_000;
pub const STAGED_ENTRIES_MAX: usize = 200_000;
pub const STAGED_BYTES_MAX: u64 = 512 * 1024 * 1024;
pub const SUMMARY_SURVIVORS_MAX: usize = 20;
pub const SUMMARY_MARKDOWN_BUDGET_BYTES: usize = 8_192;
const SUMMARY_LINE_FIELD_MAX_BYTES: usize = 160;
const BATCH_STATE_REASON_MAX_BYTES: usize = 256;
const DIFF_STDERR_BYTES_MAX: usize = 65_536;
const STAGED_WALK_DEPTH_MAX: usize = 64;
const ZERO_COMMIT_SHA: &str = "0000000000000000000000000000000000000000";

const _: () = assert!(matches!(MUTATION_DIFF_JOB_NAME.as_bytes(), [_, ..]));
const _: () = assert!(DIFF_BYTES_MAX > 0);
const _: () = assert!(CHANGED_FILES_BYTES_MAX > 0);
const _: () = assert!(WORKSPACE_MANIFEST_BYTES_MAX > 0);
const _: () = assert!(WORKSPACE_MEMBERS_MAX > 0);
const _: () = assert!(WORKSPACE_DIR_ENTRIES_MAX >= WORKSPACE_MEMBERS_MAX);
const _: () = assert!(STAGED_FILES_MAX > 0);
const _: () = assert!(STAGED_ENTRIES_MAX >= STAGED_FILES_MAX);
const _: () = assert!(STAGED_BYTES_MAX > 0);
const _: () = assert!(SUMMARY_SURVIVORS_MAX > 0);
const _: () = assert!(SUMMARY_MARKDOWN_BUDGET_BYTES > 512);
const _: () = assert!(SUMMARY_MARKDOWN_BUDGET_BYTES <= 65_535);
const _: () = assert!(SUMMARY_LINE_FIELD_MAX_BYTES > 0);
const _: () = assert!(BATCH_STATE_REASON_MAX_BYTES > 0);
const _: () = assert!(DIFF_STDERR_BYTES_MAX > 0);
const _: () = assert!(STAGED_WALK_DEPTH_MAX > 0);
const _: () = assert!(ZERO_COMMIT_SHA.len() == 40);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutationDiffPolicy {
    pub fail_on_survivor: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetRustDiff {
    NoRustChanges,
    OutsideTargetPackages,
    TouchesRust,
}

impl TargetRustDiff {
    #[must_use]
    pub const fn skip_reason(self) -> Option<&'static str> {
        match self {
            Self::NoRustChanges => Some("diff touches no Rust source files"),
            Self::OutsideTargetPackages => {
                Some("diff touches no Rust source files in target package")
            },
            Self::TouchesRust => None,
        }
    }
}

#[derive(Debug)]
pub enum DiffCommandError {
    Stopped(crate::process::StopCause),
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum StageError {
    LimitExceeded(String),
    Io(String),
}

impl std::fmt::Display for StageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LimitExceeded(message) | Self::Io(message) => formatter.write_str(message),
        }
    }
}

#[must_use]
pub fn is_nonzero_commit(sha: &str) -> bool {
    crate::job::is_commit(sha) && sha != ZERO_COMMIT_SHA
}

pub fn load_project_config(
    source: &std::path::Path,
) -> Result<Option<project_config::ProjectConfig>, String> {
    let path = source.join(PROJECT_CONFIG_FILE_NAME);
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("could not stat {PROJECT_CONFIG_FILE_NAME}: {error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return Err(format!("{PROJECT_CONFIG_FILE_NAME} must be a regular file"));
    }
    let file = std::fs::File::open(&path)
        .map_err(|error| format!("could not open {PROJECT_CONFIG_FILE_NAME}: {error}"))?;
    let cap = u64::try_from(project_config::CONFIG_BYTES_MAX.saturating_add(1)).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    file.take(cap)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("could not read {PROJECT_CONFIG_FILE_NAME}: {error}"))?;
    if bytes.len() > project_config::CONFIG_BYTES_MAX {
        return Err(format!(
            "{PROJECT_CONFIG_FILE_NAME} exceeds maximum size of {} bytes",
            project_config::CONFIG_BYTES_MAX,
        ));
    }
    let text = String::from_utf8(bytes)
        .map_err(|error| format!("{PROJECT_CONFIG_FILE_NAME} is not valid UTF-8: {error}"))?;
    assert!(text.len() <= project_config::CONFIG_BYTES_MAX);
    project_config::parse(&text)
        .map(Some)
        .map_err(|error| format!("invalid {PROJECT_CONFIG_FILE_NAME}: {error}"))
}

#[must_use]
pub fn eligible_base_sha<'a>(
    run: &'a crate::proto::Run,
    project: &crate::proto::Project,
) -> Option<&'a str> {
    let base_sha = run.base_sha.as_deref().filter(|sha| is_nonzero_commit(sha))?;
    let selected = match crate::proto::RunTriggerEvent::try_from(run.trigger_event) {
        Ok(crate::proto::RunTriggerEvent::PullRequest) => Some(base_sha),
        Ok(crate::proto::RunTriggerEvent::Push) => {
            let default_ref = format!("refs/heads/{}", project.default_branch);
            (run.ref_name == default_ref).then_some(base_sha)
        },
        _ => None,
    };
    if let Some(sha) = selected {
        assert!(is_nonzero_commit(sha));
    }
    selected
}

pub fn plan_mutation_diff_job(
    eval_job: &crate::proto::Job,
    run: &crate::proto::Run,
    project: &crate::proto::Project,
    config: &project_config::ProjectConfig,
) -> Result<Option<crate::proto::NewJobInput>, String> {
    let Some(diff_cfg) = config.mutation_diff() else {
        return Ok(None);
    };
    if !diff_cfg.enabled() {
        return Ok(None);
    }
    let Some(base_sha) = eligible_base_sha(run, project) else {
        return Ok(None);
    };
    let target = config
        .mutation_targets()
        .iter()
        .find(|candidate| candidate.name() == diff_cfg.target())
        .unwrap_or_else(|| unreachable!("validated mutation_diff.target must exist"));
    if target.tool() != project_config::MutationTool::CargoMutants {
        return Err(format!(
            "mutation_diff target `{}` uses unsupported tool `{}`",
            target.name(),
            target.tool().as_str(),
        ));
    }
    let required_arch = match crate::proto::WorkerArch::try_from(eval_job.required_arch) {
        Ok(crate::proto::WorkerArch::X8664) => crate::proto::worker_arch_input::Arch::X8664(()),
        Ok(crate::proto::WorkerArch::Aarch64) => crate::proto::worker_arch_input::Arch::Aarch64(()),
        Ok(crate::proto::WorkerArch::I686) => crate::proto::worker_arch_input::Arch::I686(()),
        Ok(crate::proto::WorkerArch::Unspecified) | Err(_) => {
            return Err(format!(
                "eval job carries unspecified or unknown required_arch {}",
                eval_job.required_arch
            ));
        },
    };
    let mut spec = serde_json::Map::new();
    spec.insert("mode".to_owned(), serde_json::json!("diff"));
    spec.insert("tool".to_owned(), serde_json::json!(target.tool()));
    spec.insert("target".to_owned(), serde_json::json!(target.name()));
    spec.insert("image".to_owned(), serde_json::json!(target.image()));
    if let Some(package) = target.package() {
        spec.insert("package".to_owned(), serde_json::json!(package));
    }
    if !target.scope().is_empty() {
        spec.insert("scope".to_owned(), serde_json::json!(target.scope()));
    }
    assert!(diff_cfg.timeout_seconds() >= project_config::MUTATION_DIFF_TIMEOUT_SECONDS_MIN);
    assert!(diff_cfg.timeout_seconds() <= project_config::MUTATION_DIFF_TIMEOUT_SECONDS_MAX);
    spec.insert("cpu_millicores".to_owned(), serde_json::json!(target.cpu_millicores()));
    spec.insert("memory_mib".to_owned(), serde_json::json!(target.memory_mib()));
    if let Some(weight) = target.ci_slot_weight() {
        spec.insert("ci_slot_weight".to_owned(), serde_json::json!(weight));
    }
    spec.insert("duration_seconds".to_owned(), serde_json::json!(diff_cfg.timeout_seconds()));
    spec.insert("fail_on_survivor".to_owned(), serde_json::json!(diff_cfg.fail_on_survivor()));
    spec.insert("base_sha".to_owned(), serde_json::json!(base_sha));
    let spec_json = serde_json::Value::Object(spec).to_string();
    assert_ne!(spec_json, "");
    Ok(Some(crate::proto::NewJobInput {
        name: MUTATION_DIFF_JOB_NAME.to_owned(),
        kind: Some(crate::proto::JobKindInput {
            kind: Some(crate::proto::job_kind_input::Kind::Mutation(())),
        }),
        depends_on: Vec::new(),
        required_arch: Some(crate::proto::WorkerArchInput { arch: Some(required_arch) }),
        required_labels: eval_job.required_labels.clone(),
        spec_json,
        max_attempts: Some(1),
        matrix_group: None,
        matrix_fail_fast: None,
        matrix_max_parallel: None,
        reuse_key: None,
    }))
}

#[must_use]
pub fn extract_target_packages(package: Option<&str>, scope: &[String]) -> Vec<String> {
    let mut packages = Vec::new();
    let mut push_unique = |name: &str| {
        let trimmed = name.trim();
        if !trimmed.is_empty() && !packages.iter().any(|existing| existing == trimmed) {
            packages.push(trimmed.to_owned());
        }
    };
    if let Some(pkg) = package {
        push_unique(pkg);
    }
    let mut index = 0;
    while index < scope.len() {
        let arg = scope[index].as_str();
        if arg == "--" {
            break;
        }
        if arg == "--package" || arg == "-p" {
            if let Some(next) = scope.get(index + 1) {
                push_unique(next);
            }
            index += 2;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--package=") {
            push_unique(value);
        } else if let Some(value) = arg.strip_prefix("-p=") {
            push_unique(value);
        } else if let Some(value) = arg.strip_prefix("-p")
            && !value.is_empty()
        {
            push_unique(value);
        }
        index += 1;
    }
    assert!(packages.iter().all(|pkg| !pkg.is_empty() && pkg == pkg.trim()));
    packages
}

#[derive(serde::Deserialize)]
struct RawCargoManifest {
    #[serde(default)]
    package: Option<RawCargoPackage>,
    #[serde(default)]
    workspace: Option<RawCargoWorkspace>,
}

#[derive(serde::Deserialize)]
struct RawCargoPackage {
    name: String,
}

#[derive(serde::Deserialize)]
struct RawCargoWorkspace {
    #[serde(default)]
    members: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
}

fn read_manifest(path: &std::path::Path) -> Option<RawCargoManifest> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let cap = u64::try_from(WORKSPACE_MANIFEST_BYTES_MAX.saturating_add(1)).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes).ok()?;
    if bytes.len() > WORKSPACE_MANIFEST_BYTES_MAX {
        return None;
    }
    assert!(bytes.len() <= WORKSPACE_MANIFEST_BYTES_MAX);
    let text = std::str::from_utf8(&bytes).ok()?;
    toml::from_str(text).ok()
}

fn normalize_rel_path(path: &str) -> String {
    let trimmed = path.trim().trim_start_matches("./").trim_end_matches('/');
    assert!(!trimmed.starts_with("./"));
    assert!(!trimmed.ends_with('/'));
    trimmed.to_owned()
}

fn has_no_symlink_components(root: &std::path::Path, rel: &str) -> bool {
    let mut current = root.to_path_buf();
    for segment in rel.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return false;
        }
        current.push(segment);
        let Ok(meta) = std::fs::symlink_metadata(&current) else {
            return false;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            return false;
        }
    }
    true
}

fn scan_workspace_dir(
    source: &std::path::Path,
    parent_rel: Option<&str>,
    out: &mut Vec<String>,
) -> bool {
    let parent = match parent_rel {
        Some(prefix) => {
            assert_ne!(prefix, "");
            if !has_no_symlink_components(source, prefix) {
                return false;
            }
            source.join(prefix)
        },
        None => source.to_path_buf(),
    };
    let Ok(entries) = std::fs::read_dir(&parent) else {
        return false;
    };
    let mut scanned = 0_usize;
    for entry_result in entries {
        scanned += 1;
        if scanned > WORKSPACE_DIR_ENTRIES_MAX {
            return false;
        }
        let Ok(entry) = entry_result else {
            return false;
        };
        let Ok(file_type) = entry.file_type() else {
            return false;
        };
        if !file_type.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let manifest_ok = std::fs::symlink_metadata(entry.path().join("Cargo.toml"))
            .is_ok_and(|meta| meta.file_type().is_file());
        if manifest_ok {
            let member = match parent_rel {
                Some(prefix) => format!("{prefix}/{name}"),
                None => name,
            };
            out.push(member);
            if out.len() > WORKSPACE_MEMBERS_MAX {
                return false;
            }
        }
    }
    assert!(scanned <= WORKSPACE_DIR_ENTRIES_MAX);
    assert!(out.len() <= WORKSPACE_MEMBERS_MAX);
    true
}

fn expand_member_pattern(source: &std::path::Path, pattern: &str, out: &mut Vec<String>) -> bool {
    let clean = normalize_rel_path(pattern);
    if clean.is_empty() || clean == "." {
        return true;
    }
    if clean.contains("..") || clean.starts_with('/') {
        return false;
    }
    if !clean.contains('*') && !clean.contains('?') && !clean.contains('[') {
        if out.len() >= WORKSPACE_MEMBERS_MAX {
            return false;
        }
        out.push(clean);
        assert!(out.len() <= WORKSPACE_MEMBERS_MAX);
        return true;
    }
    if clean == "*" {
        return scan_workspace_dir(source, None, out);
    }
    let Some(prefix) = clean.strip_suffix("/*") else {
        return false;
    };
    if prefix.is_empty() || prefix.contains('*') || prefix.contains('?') || prefix.contains('[') {
        return false;
    }
    scan_workspace_dir(source, Some(prefix), out)
}

struct WorkspaceLayout {
    package_dirs: std::collections::BTreeMap<String, String>,
    member_dirs: Vec<String>,
}

fn resolve_workspace_layout(source: &std::path::Path) -> Option<WorkspaceLayout> {
    let root_manifest = read_manifest(&source.join("Cargo.toml"))?;
    let mut package_dirs = std::collections::BTreeMap::new();
    let mut member_dirs = Vec::new();
    if let Some(pkg) = root_manifest.package {
        package_dirs.insert(pkg.name, String::new());
    }
    if let Some(workspace) = root_manifest.workspace {
        if workspace.members.len() > WORKSPACE_MEMBERS_MAX {
            return None;
        }
        let excluded: std::collections::BTreeSet<String> =
            workspace.exclude.iter().map(|item| normalize_rel_path(item)).collect();
        let mut expanded = Vec::new();
        for pattern in &workspace.members {
            if !expand_member_pattern(source, pattern, &mut expanded) {
                return None;
            }
            assert!(expanded.len() <= WORKSPACE_MEMBERS_MAX);
        }
        for member in expanded {
            if excluded.contains(&member) {
                continue;
            }
            let manifest_path = source.join(&member).join("Cargo.toml");
            let member_manifest = read_manifest(&manifest_path)?;
            if let Some(pkg) = member_manifest.package {
                package_dirs.insert(pkg.name, member.clone());
            }
            if !member_dirs.contains(&member) {
                member_dirs.push(member);
            }
        }
    }
    assert!(member_dirs.len() <= WORKSPACE_MEMBERS_MAX);
    Some(WorkspaceLayout { package_dirs, member_dirs })
}

fn path_in_dir(file: &str, dir: &str) -> bool {
    assert_ne!(dir, "");
    file.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/'))
}

#[must_use]
pub fn diff_touches_target_rust_sources(
    source: &std::path::Path,
    changed_files: &[String],
    target_packages: &[String],
) -> TargetRustDiff {
    let rust_files: Vec<String> = changed_files
        .iter()
        .map(|path| normalize_rel_path(path))
        .filter(|path| {
            std::path::Path::new(path).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
        })
        .collect();
    if rust_files.is_empty() {
        return TargetRustDiff::NoRustChanges;
    }
    if target_packages.is_empty() {
        return TargetRustDiff::TouchesRust;
    }
    let Some(layout) = resolve_workspace_layout(source) else {
        return TargetRustDiff::TouchesRust;
    };
    let mut matched_dirs = Vec::with_capacity(target_packages.len());
    for package in target_packages {
        let Some(dir) = layout.package_dirs.get(package) else {
            return TargetRustDiff::TouchesRust;
        };
        matched_dirs.push(dir.as_str());
    }
    assert_eq!(matched_dirs.len(), target_packages.len());
    let touches = rust_files.iter().any(|file| {
        matched_dirs.iter().any(|dir| {
            if dir.is_empty() {
                !layout.member_dirs.iter().any(|member| path_in_dir(file, member))
            } else {
                path_in_dir(file, dir)
            }
        })
    });
    if touches { TargetRustDiff::TouchesRust } else { TargetRustDiff::OutsideTargetPackages }
}

pub(crate) async fn run_git_capture(
    source: &std::path::Path,
    args: &[&str],
    env: &[(String, String)],
    max_stdout_bytes: usize,
    stopper: &mut crate::process::Stopper,
) -> Result<Vec<u8>, DiffCommandError> {
    use tokio::io::AsyncReadExt as _;

    assert_ne!(args.len(), 0);
    assert!(max_stdout_bytes > 0);
    let subcommand = args[0];
    let mut command = tokio::process::Command::new("git");
    command
        .args(args)
        .current_dir(source)
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|error| {
        DiffCommandError::Failed(format!("could not start `git {subcommand}`: {error}"))
    })?;
    let Some(stdout_pipe) = child.stdout.take() else {
        unreachable!("git stdout was piped");
    };
    let Some(stderr_pipe) = child.stderr.take() else {
        unreachable!("git stderr was piped");
    };
    let stdout_cap = u64::try_from(max_stdout_bytes.saturating_add(1)).unwrap_or(u64::MAX);
    let stderr_cap = u64::try_from(DIFF_STDERR_BYTES_MAX).unwrap_or(u64::MAX);

    let output = tokio::select! {
        biased;
        cause = stopper.wait() => {
            if let Err(error) = child.kill().await
                && error.kind() != std::io::ErrorKind::InvalidInput
            {
                tracing::warn!(%error, "failed to kill git helper process");
            }
            if let Err(error) = child.wait().await {
                tracing::warn!(%error, "failed to reap git helper process");
            }
            return Err(DiffCommandError::Stopped(cause));
        },
        res = async {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let mut stdout_reader = stdout_pipe.take(stdout_cap);
            let mut stderr_reader = stderr_pipe.take(stderr_cap);
            let (out_res, err_res) = tokio::join!(
                stdout_reader.read_to_end(&mut stdout),
                stderr_reader.read_to_end(&mut stderr),
            );
            out_res?;
            err_res?;
            let status = child.wait().await?;
            Ok::<_, std::io::Error>((status, stdout, stderr))
        } => res.map_err(|error| {
            DiffCommandError::Failed(format!("failed reading `git {subcommand}` output: {error}"))
        })?,
    };
    let (status, stdout, stderr) = output;
    if !status.success() {
        let stderr_text = String::from_utf8_lossy(&stderr).trim().to_owned();
        return Err(DiffCommandError::Failed(format!(
            "`git {subcommand}` failed ({status}): {stderr_text}"
        )));
    }
    if stdout.len() > max_stdout_bytes {
        return Err(DiffCommandError::Failed(format!(
            "`git {subcommand}` output exceeded maximum size of {max_stdout_bytes} bytes"
        )));
    }
    assert!(stdout.len() <= max_stdout_bytes);
    Ok(stdout)
}

pub async fn list_changed_files(
    source: &std::path::Path,
    base_sha: &str,
    head_sha: &str,
    env: &[(String, String)],
    stopper: &mut crate::process::Stopper,
) -> Result<Vec<String>, DiffCommandError> {
    assert!(is_nonzero_commit(base_sha));
    assert!(is_nonzero_commit(head_sha));
    let raw = run_git_capture(
        source,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--merge-base",
            "--name-only",
            "--diff-filter=ACMR",
            "-z",
            base_sha,
            head_sha,
            "--",
        ],
        env,
        CHANGED_FILES_BYTES_MAX,
        stopper,
    )
    .await?;
    let mut files = Vec::new();
    for entry in raw.split(|byte| *byte == 0) {
        if entry.is_empty() {
            continue;
        }
        let path = std::str::from_utf8(entry).map_err(|error| {
            DiffCommandError::Failed(format!("changed file path is not UTF-8: {error}"))
        })?;
        files.push(path.to_owned());
    }
    Ok(files)
}

pub async fn generate_unified_diff(
    source: &std::path::Path,
    base_sha: &str,
    head_sha: &str,
    env: &[(String, String)],
    stopper: &mut crate::process::Stopper,
) -> Result<Vec<u8>, DiffCommandError> {
    assert!(is_nonzero_commit(base_sha));
    assert!(is_nonzero_commit(head_sha));
    let diff = run_git_capture(
        source,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--merge-base",
            base_sha,
            head_sha,
            "--",
        ],
        env,
        DIFF_BYTES_MAX,
        stopper,
    )
    .await?;
    assert!(diff.len() <= DIFF_BYTES_MAX);
    Ok(diff)
}

pub fn insert_in_diff_arg(args: &mut Vec<String>, diff_path: String) {
    assert_ne!(diff_path, "");
    let before_len = args.len();
    let insert_at = args.iter().position(|arg| arg == "--").unwrap_or(args.len());
    args.insert(insert_at, diff_path);
    args.insert(insert_at, "--in-diff".to_owned());
    assert_eq!(args.len(), before_len + 2);
}

#[cfg(unix)]
fn staged_file_mode(meta: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    if (meta.permissions().mode() & 0o111) != 0 { 0o755 } else { 0o644 }
}

#[cfg(not(unix))]
fn staged_file_mode(_meta: &std::fs::Metadata) -> u32 {
    0o644
}

#[cfg(unix)]
fn set_readable_mode(path: &std::path::Path, mode: u32) -> Result<(), StageError> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).map_err(|error| {
        StageError::Io(format!("could not set permissions on {}: {error}", path.display()))
    })
}

#[cfg(not(unix))]
fn set_readable_mode(_path: &std::path::Path, _mode: u32) -> Result<(), StageError> {
    Ok(())
}

fn remove_existing_path(path: &std::path::Path) -> Result<(), StageError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(StageError::Io(format!("could not stat {}: {error}", path.display())));
        },
    };
    let result = if metadata.file_type().is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    result.map_err(|error| {
        StageError::Io(format!("could not clear previous staged path {}: {error}", path.display()))
    })
}

struct StageCounters {
    entries: usize,
    files: usize,
    bytes: u64,
}

fn copy_source_tree(
    root_src: &std::path::Path,
    root_dst: &std::path::Path,
) -> Result<(), StageError> {
    let mut counters = StageCounters { entries: 0, files: 0, bytes: 0 };
    let mut worklist = vec![(root_src.to_path_buf(), root_dst.to_path_buf(), 0_usize)];

    while let Some((src_dir, dst_dir, depth)) = worklist.pop() {
        assert!(depth <= STAGED_WALK_DEPTH_MAX);
        std::fs::create_dir_all(&dst_dir).map_err(|error| {
            StageError::Io(format!("could not create staged dir {}: {error}", dst_dir.display()))
        })?;
        set_readable_mode(&dst_dir, 0o755)?;
        let entries = std::fs::read_dir(&src_dir).map_err(|error| {
            StageError::Io(format!("could not read source dir {}: {error}", src_dir.display()))
        })?;
        for entry in entries {
            counters.entries = counters.entries.saturating_add(1);
            if counters.entries > STAGED_ENTRIES_MAX {
                return Err(StageError::LimitExceeded(format!(
                    "staged mutation source exceeds {STAGED_ENTRIES_MAX} entries"
                )));
            }
            let entry = entry.map_err(|error| {
                StageError::Io(format!("could not read entry in {}: {error}", src_dir.display()))
            })?;
            let name = entry.file_name();
            if depth == 0 && (name == ".git" || name == "target") {
                continue;
            }
            let src_path = entry.path();
            let meta = std::fs::symlink_metadata(&src_path).map_err(|error| {
                StageError::Io(format!("could not stat {}: {error}", src_path.display()))
            })?;
            if meta.file_type().is_symlink() {
                continue;
            }
            let dst_path = dst_dir.join(&name);
            if meta.file_type().is_dir() {
                let next_depth = depth + 1;
                if next_depth > STAGED_WALK_DEPTH_MAX {
                    return Err(StageError::LimitExceeded(format!(
                        "repository directory depth exceeded maximum of {STAGED_WALK_DEPTH_MAX}"
                    )));
                }
                worklist.push((src_path, dst_path, next_depth));
            } else if meta.file_type().is_file() {
                counters.files = counters.files.saturating_add(1);
                if counters.files > STAGED_FILES_MAX {
                    return Err(StageError::LimitExceeded(format!(
                        "staged mutation source exceeds {STAGED_FILES_MAX} files"
                    )));
                }
                counters.bytes = counters.bytes.saturating_add(meta.len());
                if counters.bytes > STAGED_BYTES_MAX {
                    return Err(StageError::LimitExceeded(format!(
                        "staged mutation source exceeds {STAGED_BYTES_MAX} bytes"
                    )));
                }
                std::fs::copy(&src_path, &dst_path).map_err(|error| {
                    StageError::Io(format!(
                        "could not stage {} to {}: {error}",
                        src_path.display(),
                        dst_path.display()
                    ))
                })?;
                set_readable_mode(&dst_path, staged_file_mode(&meta))?;
            }
        }
    }

    assert!(counters.entries <= STAGED_ENTRIES_MAX);
    assert!(counters.files <= STAGED_FILES_MAX);
    assert!(counters.bytes <= STAGED_BYTES_MAX);
    Ok(())
}

pub fn stage_diff_inputs(
    source: &std::path::Path,
    report_dir: &std::path::Path,
    diff_bytes: &[u8],
) -> Result<std::path::PathBuf, StageError> {
    assert_ne!(diff_bytes, b"");
    assert!(diff_bytes.len() <= DIFF_BYTES_MAX);
    std::fs::create_dir_all(report_dir).map_err(|error| {
        StageError::Io(format!("could not create report dir {}: {error}", report_dir.display()))
    })?;
    set_readable_mode(report_dir, 0o755)?;
    let diff_path = report_dir.join(DIFF_FILE_NAME);
    remove_existing_path(&diff_path)?;
    std::fs::write(&diff_path, diff_bytes).map_err(|error| {
        StageError::Io(format!("could not write {}: {error}", diff_path.display()))
    })?;
    set_readable_mode(&diff_path, 0o644)?;
    let staged_src = report_dir.join(STAGED_SRC_DIR_NAME);
    remove_existing_path(&staged_src)?;
    if let Err(error) = copy_source_tree(source, &staged_src) {
        if let Err(clean_error) = remove_existing_path(&staged_src) {
            tracing::warn!(
                %clean_error,
                path = %staged_src.display(),
                "failed to clean partial staged mutation src"
            );
        }
        return Err(error);
    }
    assert!(staged_src.starts_with(report_dir));
    Ok(staged_src)
}

fn sanitize_inline(raw: &str, max_bytes: usize) -> String {
    assert!(max_bytes > 0);
    let mut out = String::with_capacity(raw.len().min(max_bytes));
    for ch in raw.chars() {
        if ch == '\0' || ch.is_control() {
            if matches!(ch, '\n' | '\r' | '\t') && !out.ends_with(' ') {
                if out.len() < max_bytes {
                    out.push(' ');
                } else {
                    break;
                }
            }
            continue;
        }
        let sanitized = if ch == '`' { '\'' } else { ch };
        let needed = sanitized.len_utf8();
        if out.len().saturating_add(needed) > max_bytes {
            break;
        }
        out.push(sanitized);
    }
    let trimmed = out.trim().to_owned();
    assert!(trimmed.len() <= max_bytes);
    assert!(!trimmed.contains('\0'));
    trimmed
}

#[must_use]
pub fn format_mutation_summary(
    target_name: &str,
    report: &artifacts::mutants::MutationReport,
    total: Option<u64>,
    diff_policy: Option<MutationDiffPolicy>,
    skipped_reason: Option<&str>,
) -> String {
    let clean_target = sanitize_inline(target_name, SUMMARY_LINE_FIELD_MAX_BYTES);
    let tested = report.total();
    let total_text = total.map_or_else(|| "?".to_owned(), |value| value.to_string());
    let mut out = if let Some(reason) = skipped_reason {
        let clean_reason = sanitize_inline(reason, SUMMARY_LINE_FIELD_MAX_BYTES);
        format!("Mutation target `{clean_target}` (diff): skipped — 0 / 0 tested ({clean_reason}).")
    } else if let Some(policy) = diff_policy {
        let mode_label = if policy.fail_on_survivor { "diff" } else { "diff, advisory" };
        format!(
            "Mutation target `{clean_target}` ({mode_label}): {tested} / {total_text} tested, \
             {} caught, {} missed, {} timeout, {} unviable.",
            report.caught,
            report.missed(),
            report.timeout,
            report.unviable,
        )
    } else {
        format!(
            "Mutation target `{clean_target}`: {tested} / {total_text} tested, {} caught, \
             {} missed, {} timeout, {} unviable.",
            report.caught,
            report.missed(),
            report.timeout,
            report.unviable,
        )
    };

    if diff_policy.is_some() && !report.missed_mutants.is_empty() {
        let header = "\n\nSurviving mutants:\n";
        let trailer_reserve = 64_usize;
        if out.len().saturating_add(header.len() + trailer_reserve) <= SUMMARY_MARKDOWN_BUDGET_BYTES
        {
            out.push_str(header);
            let mut included = 0_usize;
            for mutant in report.missed_mutants.iter().take(SUMMARY_SURVIVORS_MAX) {
                let file = sanitize_inline(mutant.file.as_str(), SUMMARY_LINE_FIELD_MAX_BYTES);
                let replacement =
                    sanitize_inline(&mutant.replacement, SUMMARY_LINE_FIELD_MAX_BYTES);
                let line = match mutant.function_name.as_deref() {
                    Some(func) if !func.trim().is_empty() => {
                        let clean_fn = sanitize_inline(func, SUMMARY_LINE_FIELD_MAX_BYTES);
                        format!(
                            "- `{file}:{}:{}` `{clean_fn}` -> `{replacement}`\n",
                            mutant.line(),
                            mutant.column(),
                        )
                    },
                    _ => format!(
                        "- `{file}:{}:{}` -> `{replacement}`\n",
                        mutant.line(),
                        mutant.column(),
                    ),
                };
                if out.len().saturating_add(line.len() + trailer_reserve)
                    > SUMMARY_MARKDOWN_BUDGET_BYTES
                {
                    break;
                }
                out.push_str(&line);
                included += 1;
            }
            let omitted = report.missed_mutants.len().saturating_sub(included);
            if omitted > 0 {
                use std::fmt::Write as _;
                writeln!(out, "- ... and {omitted} more surviving mutant(s)")
                    .unwrap_or_else(|_| unreachable!("writing to String cannot fail"));
            }
        }
    }

    assert!(!out.contains('\0'));
    assert!(out.len() <= SUMMARY_MARKDOWN_BUDGET_BYTES);
    out
}

#[must_use]
pub fn classify_mutation_outcome(
    report: &artifacts::mutants::MutationReport,
    total: Option<u64>,
    batch_state: &runner::JobState,
    interrupted: bool,
    diff_policy: Option<MutationDiffPolicy>,
    summary: String,
) -> crate::job::Ending {
    classify_mutation_outcome_for_tool(
        project_config::MutationTool::CargoMutants,
        report,
        total,
        batch_state,
        interrupted,
        diff_policy,
        summary,
    )
}

#[must_use]
pub fn classify_mutation_outcome_for_tool(
    tool: project_config::MutationTool,
    report: &artifacts::mutants::MutationReport,
    total: Option<u64>,
    batch_state: &runner::JobState,
    interrupted: bool,
    diff_policy: Option<MutationDiffPolicy>,
    summary: String,
) -> crate::job::Ending {
    assert!(!summary.contains('\0'));
    assert!(summary.len() <= SUMMARY_MARKDOWN_BUDGET_BYTES);
    let tested = report.total();
    let normal_exit = match tool {
        project_config::MutationTool::CargoMutants => matches!(
            batch_state,
            runner::JobState::Succeeded | runner::JobState::Failed { exit_code: Some(2 | 3), .. }
        ),
        project_config::MutationTool::Stryker => {
            matches!(batch_state, runner::JobState::Succeeded)
        },
    };
    let partial = total.is_some_and(|planned| tested < planned);
    let fail_on_survivor = diff_policy.is_some_and(|policy| policy.fail_on_survivor);

    if report.baseline_failed {
        return crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
            crate::proto::JobFailedInput {
                exit_code: None,
                summary_markdown: Some(format!("Unmutated baseline failed. {summary}")),
            },
        ));
    }
    if interrupted || (normal_exit && partial) {
        if fail_on_survivor && report.missed() > 0 {
            return crate::job::Ending::Complete(
                crate::proto::complete_job_request::Outcome::Failed(crate::proto::JobFailedInput {
                    exit_code: Some(2),
                    summary_markdown: Some(format!(
                        "Timed out with {} surviving mutant(s). {summary}",
                        report.missed()
                    )),
                }),
            );
        }
        return crate::job::Ending::Complete(
            crate::proto::complete_job_request::Outcome::Incomplete(
                crate::proto::JobIncompleteInput { summary_markdown: Some(summary) },
            ),
        );
    }
    if normal_exit {
        if fail_on_survivor && report.missed() > 0 {
            return crate::job::Ending::Complete(
                crate::proto::complete_job_request::Outcome::Failed(crate::proto::JobFailedInput {
                    exit_code: Some(2),
                    summary_markdown: Some(summary),
                }),
            );
        }
        return crate::job::Ending::Complete(
            crate::proto::complete_job_request::Outcome::Succeeded(
                crate::proto::JobSucceededInput { summary_markdown: Some(summary) },
            ),
        );
    }
    let clean_state = match batch_state {
        runner::JobState::Failed { exit_code: Some(code), reason } => {
            sanitize_inline(&format!("{reason} (exit code {code})"), BATCH_STATE_REASON_MAX_BYTES)
        },
        runner::JobState::Failed { exit_code: None, reason } => {
            sanitize_inline(reason, BATCH_STATE_REASON_MAX_BYTES)
        },
        other => sanitize_inline(&format!("{other:?}"), BATCH_STATE_REASON_MAX_BYTES),
    };
    crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
        crate::proto::JobFailedInput {
            exit_code: None,
            summary_markdown: Some(format!(
                "{} failed: {clean_state}. {summary}",
                tool.display_name()
            )),
        },
    ))
}

#[cfg(test)]
mod tests {
    fn sample_git(dir: &std::path::Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn sample_survivor(
        file: &str,
        line: u32,
        func: Option<&str>,
        replacement: &str,
    ) -> artifacts::mutants::SurvivingMutant {
        let loc = artifacts::mutants::Location { line, column: 5 };
        artifacts::mutants::SurvivingMutant {
            package: Some("demo".to_owned()),
            file: artifacts::layout::RelativePath::parse(file).unwrap(),
            span: artifacts::mutants::Span::new(loc, loc).unwrap(),
            function_name: func.map(str::to_owned),
            replacement: replacement.to_owned(),
            genre: None,
            diff_path: None,
            diff: None,
        }
    }

    #[test]
    fn extracts_target_packages_from_field_and_scope_args() {
        let scope = vec![
            "--package".to_owned(),
            "alpha".to_owned(),
            "--package=beta".to_owned(),
            "-p".to_owned(),
            "gamma".to_owned(),
            "-p=delta".to_owned(),
            "-pepsilon".to_owned(),
            "--jobs".to_owned(),
            "2".to_owned(),
            "--".to_owned(),
            "--package".to_owned(),
            "ignored-after-dash".to_owned(),
        ];
        assert_eq!(
            super::extract_target_packages(Some("root"), &scope),
            vec!["root", "alpha", "beta", "gamma", "delta", "epsilon"]
        );
    }

    #[test]
    fn detects_rust_vs_non_rust_and_package_scoped_diffs() {
        let temp =
            std::env::temp_dir().join(format!("garimpo-mut-diff-pkg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(temp.join("crates/alpha/src")).unwrap();
        std::fs::create_dir_all(temp.join("crates/beta/src")).unwrap();
        std::fs::create_dir_all(temp.join("src")).unwrap();
        std::fs::write(
            temp.join("Cargo.toml"),
            "[package]\nname = \"root-pkg\"\nversion = \"0.1.0\"\n\n\
             [workspace]\nmembers = [\"crates/*\"]\n",
        )
        .unwrap();
        std::fs::write(
            temp.join("crates/alpha/Cargo.toml"),
            "[package]\nname = \"alpha\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            temp.join("crates/beta/Cargo.toml"),
            "[package]\nname = \"beta\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();

        assert_eq!(
            super::diff_touches_target_rust_sources(
                &temp,
                &["README.md".to_owned(), "docs/guide.md".to_owned()],
                &["alpha".to_owned()],
            ),
            super::TargetRustDiff::NoRustChanges,
        );
        assert_eq!(
            super::diff_touches_target_rust_sources(
                &temp,
                &["crates/beta/src/lib.rs".to_owned()],
                &["alpha".to_owned()],
            ),
            super::TargetRustDiff::OutsideTargetPackages,
        );
        assert_eq!(
            super::diff_touches_target_rust_sources(
                &temp,
                &["crates/alpha/src/lib.rs".to_owned()],
                &["alpha".to_owned()],
            ),
            super::TargetRustDiff::TouchesRust,
        );
        assert_eq!(
            super::diff_touches_target_rust_sources(
                &temp,
                &["src/main.rs".to_owned()],
                &["root-pkg".to_owned()],
            ),
            super::TargetRustDiff::TouchesRust,
        );
        assert_eq!(
            super::diff_touches_target_rust_sources(
                &temp,
                &["crates/beta/src/lib.rs".to_owned()],
                &["root-pkg".to_owned()],
            ),
            super::TargetRustDiff::OutsideTargetPackages,
        );
        assert_eq!(
            super::diff_touches_target_rust_sources(
                &temp,
                &["crates/beta/src/lib.rs".to_owned()],
                &["unknown-pkg".to_owned()],
            ),
            super::TargetRustDiff::TouchesRust,
        );

        drop(std::fs::remove_dir_all(&temp));
    }

    #[test]
    fn plans_mutation_diff_job_only_when_enabled_and_eligible() {
        let config_str = r#"
[project]
slug = "demo"
repo_url = "https://github.com/lorenzolfm/demo"
default_branch = "main"

[[mutation_targets]]
name = "demo-mutants"
image = "ghcr.io/lorenzolfm/demo-mutants:main"
tool = "cargo_mutants"
package = "demo"
scope = ["--jobs", "2"]
default_duration_seconds = 3600
default_overrun_policy = "allow_overrun"
cpu_millicores = 2000
memory_mib = 2048

[mutation_diff]
enabled = true
target = "demo-mutants"
timeout_seconds = 180
fail_on_survivor = true
"#;
        let config = project_config::parse(config_str).unwrap();
        let eval_job = crate::proto::Job {
            id: 1,
            name: "nix-eval".to_owned(),
            required_arch: crate::proto::WorkerArch::X8664.into(),
            required_labels: vec!["linux".to_owned()],
            ..Default::default()
        };
        let project = crate::proto::Project {
            slug: "demo".to_owned(),
            default_branch: "main".to_owned(),
            ..Default::default()
        };
        let base = "1".repeat(40);
        let head = "2".repeat(40);

        let pr_run = crate::proto::Run {
            trigger_event: crate::proto::RunTriggerEvent::PullRequest.into(),
            ref_name: "refs/pull/42/head".to_owned(),
            head_sha: head.clone(),
            base_sha: Some(base.clone()),
            ..Default::default()
        };
        let planned =
            super::plan_mutation_diff_job(&eval_job, &pr_run, &project, &config).unwrap().unwrap();
        assert_eq!(planned.name, super::MUTATION_DIFF_JOB_NAME);
        assert_eq!(
            planned.kind,
            Some(crate::proto::JobKindInput {
                kind: Some(crate::proto::job_kind_input::Kind::Mutation(())),
            })
        );
        let spec: serde_json::Value = serde_json::from_str(&planned.spec_json).unwrap();
        assert_eq!(spec["mode"], "diff");
        assert_eq!(spec["target"], "demo-mutants");
        assert_eq!(spec["duration_seconds"], 180);
        assert_eq!(spec["fail_on_survivor"], true);
        assert_eq!(spec["base_sha"], base);

        let main_push = crate::proto::Run {
            trigger_event: crate::proto::RunTriggerEvent::Push.into(),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: head.clone(),
            base_sha: Some(base.clone()),
            ..Default::default()
        };
        assert!(
            super::plan_mutation_diff_job(&eval_job, &main_push, &project, &config)
                .unwrap()
                .is_some()
        );

        let no_base_push = crate::proto::Run { base_sha: None, ..main_push.clone() };
        assert!(
            super::plan_mutation_diff_job(&eval_job, &no_base_push, &project, &config)
                .unwrap()
                .is_none()
        );

        let other_branch_push =
            crate::proto::Run { ref_name: "refs/heads/topic".to_owned(), ..main_push };
        assert!(
            super::plan_mutation_diff_job(&eval_job, &other_branch_push, &project, &config)
                .unwrap()
                .is_none()
        );

        let disabled =
            project_config::parse(&config_str.replace("enabled = true", "enabled = false"))
                .unwrap();
        assert!(
            super::plan_mutation_diff_job(&eval_job, &pr_run, &project, &disabled)
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn generates_unified_diff_and_changed_files_from_git_commits() {
        let temp =
            std::env::temp_dir().join(format!("garimpo-mut-diff-git-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(temp.join("src")).unwrap();
        sample_git(&temp, &["init", "--quiet"]);
        std::fs::write(temp.join("README.md"), "hello\n").unwrap();
        std::fs::write(temp.join("src/lib.rs"), "pub fn add(a: i32, b: i32) -> i32 { a + b }\n")
            .unwrap();
        sample_git(&temp, &["add", "."]);
        sample_git(&temp, &["commit", "--quiet", "-m", "base"]);
        let base_sha = sample_git(&temp, &["rev-parse", "HEAD"]);

        std::fs::write(temp.join("README.md"), "hello world\n").unwrap();
        sample_git(&temp, &["add", "README.md"]);
        sample_git(&temp, &["commit", "--quiet", "-m", "docs"]);
        let docs_sha = sample_git(&temp, &["rev-parse", "HEAD"]);

        std::fs::write(
            temp.join("src/lib.rs"),
            "pub fn add(a: i32, b: i32) -> i32 { a.saturating_add(b) }\n",
        )
        .unwrap();
        sample_git(&temp, &["add", "src/lib.rs"]);
        sample_git(&temp, &["commit", "--quiet", "-m", "rust"]);
        let rust_sha = sample_git(&temp, &["rev-parse", "HEAD"]);

        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let env = vec![("PATH".to_owned(), runtime.path)];
        let shutdown = tokio_util::sync::CancellationToken::new();
        let keeper = tokio::spawn(std::future::pending());
        let mut stopper =
            crate::process::Stopper::new(shutdown, std::time::Duration::from_secs(30), keeper);

        let docs_files = super::list_changed_files(&temp, &base_sha, &docs_sha, &env, &mut stopper)
            .await
            .unwrap();
        assert_eq!(docs_files, vec!["README.md"]);
        assert_eq!(
            super::diff_touches_target_rust_sources(&temp, &docs_files, &[]),
            super::TargetRustDiff::NoRustChanges,
        );

        let rust_files = super::list_changed_files(&temp, &base_sha, &rust_sha, &env, &mut stopper)
            .await
            .unwrap();
        assert_eq!(rust_files, vec!["README.md", "src/lib.rs"]);
        assert_eq!(
            super::diff_touches_target_rust_sources(&temp, &rust_files, &[]),
            super::TargetRustDiff::TouchesRust,
        );

        let unified = super::generate_unified_diff(&temp, &base_sha, &rust_sha, &env, &mut stopper)
            .await
            .unwrap();
        let text = String::from_utf8(unified).unwrap();
        assert!(text.contains("diff --git a/src/lib.rs b/src/lib.rs"), "{text}");
        assert!(text.contains("+pub fn add(a: i32, b: i32) -> i32 { a.saturating_add(b) }"));

        drop(std::fs::remove_dir_all(&temp));
    }

    #[test]
    fn classifies_advisory_blocking_and_timeout_outcomes() {
        let with_survivor = artifacts::mutants::MutationReport {
            caught: 3,
            unviable: 0,
            timeout: 0,
            baseline_failed: false,
            missed_mutants: vec![sample_survivor("src/lib.rs", 12, Some("add"), "0")],
        };
        let clean = artifacts::mutants::MutationReport {
            caught: 4,
            unviable: 0,
            timeout: 0,
            baseline_failed: false,
            missed_mutants: Vec::new(),
        };
        let advisory = Some(super::MutationDiffPolicy { fail_on_survivor: false });
        let blocking = Some(super::MutationDiffPolicy { fail_on_survivor: true });
        let exit_missed = runner::JobState::Failed { exit_code: Some(2), reason: "missed".into() };

        let summary =
            super::format_mutation_summary("demo-mutants", &with_survivor, Some(4), advisory, None);
        assert!(summary.contains("diff, advisory"));
        assert!(summary.contains("`src/lib.rs:12:5` `add` -> `0`"), "{summary}");

        let nightly = |report, state| {
            super::classify_mutation_outcome(report, Some(4), state, false, None, summary.clone())
        };
        assert!(matches!(
            nightly(&with_survivor, &exit_missed),
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(_))
        ));
        let baseline =
            artifacts::mutants::MutationReport { baseline_failed: true, ..with_survivor.clone() };
        let killed = runner::JobState::Failed { exit_code: Some(137), reason: "killed".into() };
        for ending in [nightly(&baseline, &exit_missed), nightly(&with_survivor, &killed)] {
            assert!(matches!(
                ending,
                crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
                    _
                ))
            ));
        }

        let advisory_ending = super::classify_mutation_outcome(
            &with_survivor,
            Some(4),
            &exit_missed,
            false,
            advisory,
            summary.clone(),
        );
        assert!(matches!(
            advisory_ending,
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(_))
        ));

        let blocking_ending = super::classify_mutation_outcome(
            &with_survivor,
            Some(4),
            &exit_missed,
            false,
            blocking,
            summary.clone(),
        );
        assert!(matches!(
            blocking_ending,
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
                crate::proto::JobFailedInput { exit_code: Some(2), .. }
            ))
        ));

        let blocking_clean = super::classify_mutation_outcome(
            &clean,
            Some(4),
            &runner::JobState::Succeeded,
            false,
            blocking,
            "ok".to_owned(),
        );
        assert!(matches!(
            blocking_clean,
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(_))
        ));

        let advisory_timeout = super::classify_mutation_outcome(
            &with_survivor,
            Some(10),
            &runner::JobState::TimedOut,
            true,
            advisory,
            summary.clone(),
        );
        assert!(matches!(
            advisory_timeout,
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Incomplete(
                _
            ))
        ));

        let blocking_timeout_with_survivor = super::classify_mutation_outcome(
            &with_survivor,
            Some(10),
            &runner::JobState::TimedOut,
            true,
            blocking,
            summary,
        );
        assert!(matches!(
            blocking_timeout_with_survivor,
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
                crate::proto::JobFailedInput { exit_code: Some(2), .. }
            ))
        ));

        let blocking_timeout_clean = super::classify_mutation_outcome(
            &clean,
            Some(10),
            &runner::JobState::TimedOut,
            true,
            blocking,
            "partial".to_owned(),
        );
        assert!(matches!(
            blocking_timeout_clean,
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Incomplete(
                _
            ))
        ));

        let stryker_failure = super::classify_mutation_outcome_for_tool(
            project_config::MutationTool::Stryker,
            &clean,
            Some(4),
            &runner::JobState::Failed { exit_code: Some(1), reason: "runner crashed".into() },
            false,
            None,
            "summary".to_owned(),
        );
        match stryker_failure {
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
                failed,
            )) => {
                let text = failed.summary_markdown.unwrap();
                assert!(text.starts_with("stryker failed:"), "{text}");
                assert!(!text.contains("cargo-mutants"), "{text}");
            },
            other => panic!("expected failed ending, got {other:?}"),
        }
    }

    #[test]
    fn inserts_in_diff_flag_before_double_dash() {
        let mut args = vec![
            "--package".to_owned(),
            "demo".to_owned(),
            "--".to_owned(),
            "--nocapture".to_owned(),
        ];
        super::insert_in_diff_arg(&mut args, "/data/diff".to_owned());
        assert_eq!(args, vec!["--package", "demo", "--in-diff", "/data/diff", "--", "--nocapture"]);

        let mut plain = vec!["--package".to_owned(), "demo".to_owned()];
        super::insert_in_diff_arg(&mut plain, "/data/diff".to_owned());
        assert_eq!(plain, vec!["--package", "demo", "--in-diff", "/data/diff"]);
    }

    #[tokio::test]
    async fn uses_merge_base_so_diverged_main_commits_do_not_pollute_pr_diff() {
        let temp =
            std::env::temp_dir().join(format!("garimpo-mut-diff-div-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(temp.join("src")).unwrap();
        sample_git(&temp, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(temp.join("README.md"), "base\n").unwrap();
        std::fs::write(temp.join("src/lib.rs"), "pub fn a() -> i32 { 1 }\n").unwrap();
        std::fs::write(temp.join("src/other.rs"), "pub fn b() -> i32 { 2 }\n").unwrap();
        sample_git(&temp, &["add", "."]);
        sample_git(&temp, &["commit", "--quiet", "-m", "base"]);

        sample_git(&temp, &["checkout", "--quiet", "-b", "pr-docs"]);
        std::fs::write(temp.join("README.md"), "pr docs change\n").unwrap();
        sample_git(&temp, &["add", "README.md"]);
        sample_git(&temp, &["commit", "--quiet", "-m", "pr docs"]);
        let pr_docs_sha = sample_git(&temp, &["rev-parse", "HEAD"]);

        sample_git(&temp, &["checkout", "--quiet", "-b", "pr-rust"]);
        std::fs::write(temp.join("src/lib.rs"), "pub fn a() -> i32 { 10 }\n").unwrap();
        sample_git(&temp, &["add", "src/lib.rs"]);
        sample_git(&temp, &["commit", "--quiet", "-m", "pr rust"]);
        let pr_rust_sha = sample_git(&temp, &["rev-parse", "HEAD"]);

        sample_git(&temp, &["checkout", "--quiet", "main"]);
        std::fs::write(temp.join("src/other.rs"), "pub fn b() -> i32 { 99 }\n").unwrap();
        sample_git(&temp, &["add", "src/other.rs"]);
        sample_git(&temp, &["commit", "--quiet", "-m", "main advanced"]);
        let moved_main_sha = sample_git(&temp, &["rev-parse", "HEAD"]);

        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let env = vec![("PATH".to_owned(), runtime.path)];
        let shutdown = tokio_util::sync::CancellationToken::new();
        let keeper = tokio::spawn(std::future::pending());
        let mut stopper =
            crate::process::Stopper::new(shutdown, std::time::Duration::from_secs(30), keeper);

        let docs_files =
            super::list_changed_files(&temp, &moved_main_sha, &pr_docs_sha, &env, &mut stopper)
                .await
                .unwrap();
        assert_eq!(docs_files, vec!["README.md"]);
        assert_eq!(
            super::diff_touches_target_rust_sources(&temp, &docs_files, &[]),
            super::TargetRustDiff::NoRustChanges,
        );

        let rust_files =
            super::list_changed_files(&temp, &moved_main_sha, &pr_rust_sha, &env, &mut stopper)
                .await
                .unwrap();
        assert_eq!(rust_files, vec!["README.md", "src/lib.rs"]);

        let unified =
            super::generate_unified_diff(&temp, &moved_main_sha, &pr_rust_sha, &env, &mut stopper)
                .await
                .unwrap();
        let text = String::from_utf8(unified).unwrap();
        assert!(text.contains("diff --git a/src/lib.rs b/src/lib.rs"), "{text}");
        assert!(!text.contains("src/other.rs"), "{text}");

        drop(std::fs::remove_dir_all(&temp));
    }

    #[test]
    fn rejects_zero_commit_sha_in_eligible_base_sha() {
        let project = crate::proto::Project {
            slug: "demo".to_owned(),
            default_branch: "main".to_owned(),
            ..Default::default()
        };
        let run = crate::proto::Run {
            trigger_event: crate::proto::RunTriggerEvent::Push.into(),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: "2".repeat(40),
            base_sha: Some("0".repeat(40)),
            ..Default::default()
        };
        assert_eq!(super::eligible_base_sha(&run, &project), None);
    }

    #[test]
    fn stage_diff_inputs_preserves_exec_mode_handles_dangling_symlink_and_cleans_on_error() {
        let temp =
            std::env::temp_dir().join(format!("garimpo-mut-diff-stage-{}", uuid::Uuid::new_v4()));
        let src = temp.join("src");
        let report_dir = temp.join("report");
        std::fs::create_dir_all(src.join("scripts")).unwrap();
        std::fs::create_dir_all(&report_dir).unwrap();
        let script = src.join("scripts/check.sh");
        let regular = src.join("lib.rs");
        std::fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::write(&regular, "pub fn x() {}\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::set_permissions(&regular, std::fs::Permissions::from_mode(0o600)).unwrap();
            std::os::unix::fs::symlink(
                temp.join("does-not-exist"),
                report_dir.join(super::STAGED_SRC_DIR_NAME),
            )
            .unwrap();
        }

        let staged = super::stage_diff_inputs(&src, &report_dir, b"--- a/x\n+++ b/x\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let script_mode =
                std::fs::metadata(staged.join("scripts/check.sh")).unwrap().permissions().mode()
                    & 0o777;
            let regular_mode =
                std::fs::metadata(staged.join("lib.rs")).unwrap().permissions().mode() & 0o777;
            assert_eq!(script_mode, 0o755);
            assert_eq!(regular_mode, 0o644);
        }

        let mut deep = src.join("deep");
        for level in 0..=super::STAGED_WALK_DEPTH_MAX {
            deep = deep.join(format!("d{level}"));
        }
        std::fs::create_dir_all(&deep).unwrap();
        let err = super::stage_diff_inputs(&src, &report_dir, b"--- a/x\n+++ b/x\n").unwrap_err();
        assert!(matches!(err, super::StageError::LimitExceeded(_)), "{err:?}");
        assert!(
            std::fs::symlink_metadata(report_dir.join(super::STAGED_SRC_DIR_NAME)).is_err(),
            "partial staged src must be removed on staging failure",
        );

        drop(std::fs::remove_dir_all(&temp));
    }

    #[test]
    fn format_mutation_summary_sanitizes_nul_and_oversized_target_name() {
        let report = artifacts::mutants::MutationReport {
            caught: 0,
            unviable: 0,
            timeout: 0,
            baseline_failed: false,
            missed_mutants: Vec::new(),
        };
        let huge_target = format!("bad\0`target`{}", "x".repeat(10_000));
        let summary = super::format_mutation_summary(
            &huge_target,
            &report,
            Some(0),
            Some(super::MutationDiffPolicy { fail_on_survivor: false }),
            Some("no\0rust"),
        );
        assert!(!summary.contains('\0'));
        assert!(summary.len() <= super::SUMMARY_MARKDOWN_BUDGET_BYTES);
    }
}
