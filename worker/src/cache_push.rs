use base64::Engine as _;
use sha2::Digest as _;
use std::io::Write as _;
use tokio::io::AsyncReadExt as _;

pub type LocalPathInfo = nix_cache_core::ParsedPathInfo;

pub use nix_cache_core::parse_path_info_json;

pub const QUERY_MISSING_PATHS_BATCH_MAX: usize = 1_024;
pub const CACHE_PUSH_ROOT_PATHS_MAX: usize = 4_096;
pub const CACHE_PUSH_CLOSURE_PATHS_MAX: usize = nix_cache_core::CLOSURE_PATHS_MAX;
pub const CACHE_PUSH_BYTES_MAX: u64 = 32 * 1024 * 1024 * 1024;
pub const CACHE_NAR_BYTES_MAX: u64 = nix_cache_core::CACHE_NAR_BYTES_MAX;
pub const CACHE_NAR_UNCOMPRESSED_BYTES_MAX: u64 = nix_cache_core::CACHE_NAR_UNCOMPRESSED_BYTES_MAX;
pub const UPLOAD_NAR_CHUNK_BYTES: usize = 256 * 1024;
pub const UPLOAD_NAR_CHUNKS_MAX: u32 = 131_072;
pub const OUTPUT_DISCOVERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
pub const PATH_INFO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
pub const UPLOAD_SINGLE_NAR_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);
pub const CACHE_PUSH_TOTAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);
pub const CACHE_PUSH_CONCURRENCY_MAX: usize = 4;

const MACHINE_PUSH_CONCURRENCY_MAX: usize = 1;

const PATH_INFO_ROOT_BATCH_MAX: usize = 256;
const EVAL_OUTPUT_BYTES_MAX: usize = 16 * 1024 * 1024;
const STDERR_BYTES_MAX: usize = 64 * 1024;
const ZSTD_COMPRESSION_LEVEL: i32 = 3;
const DUMP_BUFFER_BYTES: usize = 64 * 1024;
const UPLOAD_CHANNEL_BUFFER: usize = 4;
const TEMP_ATTEMPTS_MAX: u32 = 16;
const DIR_ENTRIES_MAX: usize = 4_096;
const COMPRESSOR_CLEANUP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
const CANCELLED_ERROR: &str = "cancelled by worker shutdown";

const CHECKS_OUTPUTS_APPLY_EXPR: &str = "checks: if builtins.isAttrs checks then \
    builtins.concatMap (name: let drv = checks.${name}; in if builtins.isAttrs drv && (drv.type \
    or null) == \"derivation\" then builtins.concatMap (outName: if drv ? ${outName} && \
    builtins.isAttrs drv.${outName} && drv.${outName} ? outPath then [ \
    (builtins.unsafeDiscardStringContext drv.${outName}.outPath) ] else if outName == \"out\" && \
    drv ? outPath then [ (builtins.unsafeDiscardStringContext drv.outPath) ] else [ ]) \
    (drv.outputs or [ \"out\" ]) else [ ]) (builtins.attrNames checks) else [ ]";

const ALL_SYSTEMS_CHECKS_OUTPUTS_APPLY_EXPR: &str = "allChecks: if builtins.isAttrs allChecks \
    then builtins.concatMap (sys: let checks = allChecks.${sys}; in if builtins.isAttrs checks \
    then builtins.concatMap (name: let drv = checks.${name}; in if builtins.isAttrs drv && \
    (drv.type or null) == \"derivation\" then builtins.concatMap (outName: if drv ? ${outName} && \
    builtins.isAttrs drv.${outName} && drv.${outName} ? outPath then [ \
    (builtins.unsafeDiscardStringContext drv.${outName}.outPath) ] else if outName == \"out\" && \
    drv ? outPath then [ (builtins.unsafeDiscardStringContext drv.outPath) ] else [ ]) \
    (drv.outputs or [ \"out\" ]) else [ ]) (builtins.attrNames checks) else [ ]) \
    (builtins.attrNames allChecks) else [ ]";

const _: () = assert!(QUERY_MISSING_PATHS_BATCH_MAX > 0);
const _: () = assert!(CACHE_PUSH_CONCURRENCY_MAX > 0);
const _: () = assert!(CACHE_PUSH_CONCURRENCY_MAX <= CACHE_PUSH_CLOSURE_PATHS_MAX);
const _: () = assert!(MACHINE_PUSH_CONCURRENCY_MAX > 0);
const _: () = assert!(MACHINE_PUSH_CONCURRENCY_MAX <= CACHE_PUSH_CONCURRENCY_MAX);
const _: () = assert!(CACHE_PUSH_ROOT_PATHS_MAX > 0);
const _: () = assert!(CACHE_PUSH_CLOSURE_PATHS_MAX >= CACHE_PUSH_ROOT_PATHS_MAX);
const _: () = assert!(CACHE_NAR_BYTES_MAX <= CACHE_NAR_UNCOMPRESSED_BYTES_MAX);
const _: () = assert!(CACHE_PUSH_BYTES_MAX >= CACHE_NAR_BYTES_MAX);
const _: () = assert!(UPLOAD_NAR_CHUNK_BYTES > 0);
const _: () = assert!(UPLOAD_NAR_CHUNK_BYTES <= 256 * 1024);
const _: () = assert!(UPLOAD_NAR_CHUNKS_MAX > 0);
const _: () = assert!(PATH_INFO_ROOT_BATCH_MAX > 0);
const _: () = assert!(DIR_ENTRIES_MAX > 0);

static TEMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PushSummary {
    pub root_paths: usize,
    pub closure_paths: usize,
    pub missing_paths: usize,
    pub uploaded: usize,
    pub already_present: usize,
    pub bytes_uploaded: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub discovery: std::time::Duration,
    pub path_info: std::time::Duration,
    pub push: std::time::Duration,
}

impl Limits {
    pub const JOB: Self = Self {
        discovery: OUTPUT_DISCOVERY_TIMEOUT,
        path_info: PATH_INFO_TIMEOUT,
        push: CACHE_PUSH_TOTAL_TIMEOUT,
    };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outputs {
    pub invocation: NixInvocation,
    pub roots: Vec<String>,
    pub absent: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixCommandKind {
    FlakeCheck { flake_ref: String, all_systems: bool, no_build: bool },
    Build { installables: Vec<String>, out_link: Option<String>, no_link: bool },
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixInvocation {
    pub nix_binary: String,
    pub store_uri: Option<String>,
    pub system_override: Option<String>,
    pub impure: bool,
    pub kind: NixCommandKind,
}

#[must_use]
pub fn is_valid_store_path(text: &str) -> bool {
    nix_cache_core::is_store_path(text)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SigningKey {
    name: String,
    key: ed25519_dalek::VerifyingKey,
}

impl SigningKey {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (name, encoded) = text.split_once(':')?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
        let key = ed25519_dalek::VerifyingKey::from_bytes(&bytes.try_into().ok()?).ok()?;
        (!name.is_empty()).then(|| Self { name: name.to_owned(), key })
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn signature<'info>(&self, info: &'info LocalPathInfo) -> Option<&'info str> {
        let mut named = info
            .signatures
            .iter()
            .filter(|signature| {
                signature.split_once(':').is_some_and(|(name, _)| name == self.name)
            })
            .peekable();
        named.peek()?;
        let fingerprint = fingerprint(info);
        named.find(|signature| self.signed(&fingerprint, signature)).map(String::as_str)
    }

    fn signed(&self, fingerprint: &str, signature: &str) -> bool {
        let Some((name, encoded)) = signature.split_once(':') else {
            return false;
        };
        name == self.name
            && base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .ok()
                .and_then(|bytes| ed25519_dalek::Signature::from_slice(&bytes).ok())
                .is_some_and(|signature| {
                    self.key.verify_strict(fingerprint.as_bytes(), &signature).is_ok()
                })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpstreamKeys(Vec<SigningKey>);

impl UpstreamKeys {
    #[must_use]
    pub fn parse(texts: &[String]) -> Self {
        let mut keys = Vec::new();
        for text in texts.iter().take(nix_cache_core::NIX_UPSTREAM_KEYS_COUNT_MAX) {
            if let Some(key) = SigningKey::parse(text) {
                keys.push(key);
            } else {
                tracing::warn!(key = text, "ignoring an invalid upstream cache key");
            }
        }
        Self(keys)
    }

    #[must_use]
    pub fn signed(&self, info: &LocalPathInfo) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let fingerprint = fingerprint(info);
        info.signatures
            .iter()
            .any(|signature| self.0.iter().any(|key| key.signed(&fingerprint, signature)))
    }
}

fn fingerprint(info: &LocalPathInfo) -> String {
    assert!(info.references.is_sorted());
    let references: Vec<String> = info
        .references
        .iter()
        .map(|name| format!("{}{name}", nix_cache_core::NIX_STORE_PREFIX))
        .collect();
    format!(
        "1;{};sha256:{};{};{}",
        info.store_path,
        nix_cache_core::encode_nixbase32_sha256(&info.nar_sha256),
        info.nar_size,
        references.join(",")
    )
}

pub fn parse_nix_sha256(text: &str) -> Result<[u8; nix_cache_core::SHA256_BYTES], String> {
    nix_cache_core::parse_nix_sha256(text).map_err(|error| error.to_string())
}

fn is_nix_binary(program: &str) -> bool {
    std::path::Path::new(program).file_name().and_then(std::ffi::OsStr::to_str) == Some("nix")
}

fn flag_extra_arity(flag: &str) -> usize {
    match flag {
        "--option" | "--arg" | "--argstr" | "--override-input" => 2,
        "-o"
        | "--out-link"
        | "--profile"
        | "-f"
        | "--file"
        | "-I"
        | "--include"
        | "--extra-experimental-features"
        | "--experimental-features"
        | "--system"
        | "--store"
        | "--eval-store"
        | "-j"
        | "--max-jobs"
        | "--cores"
        | "--log-format"
        | "--inputs-from"
        | "--substituters"
        | "--extra-substituters"
        | "--trusted-public-keys"
        | "--extra-trusted-public-keys"
        | "--builders"
        | "--max-silent-time"
        | "--timeout" => 1,
        _ => 0,
    }
}

#[must_use]
pub fn extract_nix_invocation(command: &[String]) -> NixInvocation {
    let Some(first) = command.first() else {
        return NixInvocation {
            nix_binary: "nix".to_owned(),
            store_uri: None,
            system_override: None,
            impure: false,
            kind: NixCommandKind::Other,
        };
    };
    if !is_nix_binary(first) {
        return NixInvocation {
            nix_binary: "nix".to_owned(),
            store_uri: None,
            system_override: None,
            impure: false,
            kind: NixCommandKind::Other,
        };
    }

    let mut store_uri = None;
    let mut system_override = None;
    let mut impure = false;
    let mut all_systems = false;
    let mut no_build = false;
    let mut no_link = false;
    let mut out_link = None;
    let mut positionals: Vec<String> = Vec::new();
    let mut index = 1_usize;
    let mut after_double_dash = false;

    while index < command.len() {
        let arg = &command[index];
        if after_double_dash {
            positionals.push(arg.clone());
            index += 1;
            continue;
        }
        if arg == "--" {
            after_double_dash = true;
            index += 1;
            continue;
        }
        if arg == "--impure" {
            impure = true;
            index += 1;
            continue;
        }
        if arg == "--all-systems" {
            all_systems = true;
            index += 1;
            continue;
        }
        if arg == "--no-build" {
            no_build = true;
            index += 1;
            continue;
        }
        if arg == "--no-link" {
            no_link = true;
            index += 1;
            continue;
        }
        if let Some(uri) = arg.strip_prefix("--store=") {
            if !uri.is_empty() {
                store_uri = Some(uri.to_owned());
            }
            index += 1;
            continue;
        }
        if arg == "--store" {
            if let Some(uri) = command.get(index + 1) {
                if !uri.is_empty() {
                    store_uri = Some(uri.clone());
                }
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if let Some(system) = arg.strip_prefix("--system=") {
            if !system.is_empty() {
                system_override = Some(system.to_owned());
            }
            index += 1;
            continue;
        }
        if arg == "--system" {
            if let Some(system) = command.get(index + 1) {
                if !system.is_empty() {
                    system_override = Some(system.clone());
                }
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if let Some(link) = arg.strip_prefix("--out-link=") {
            if !link.is_empty() {
                out_link = Some(link.to_owned());
            }
            index += 1;
            continue;
        }
        if arg == "-o" || arg == "--out-link" {
            if let Some(link) = command.get(index + 1) {
                if !link.is_empty() {
                    out_link = Some(link.clone());
                }
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if arg.starts_with('-') {
            let arity = if arg.contains('=') { 0 } else { flag_extra_arity(arg) };
            index = index.saturating_add(1 + arity);
            continue;
        }
        positionals.push(arg.clone());
        index += 1;
    }

    let kind = match positionals.as_slice() {
        [sub, action, rest @ ..] if sub == "flake" && action == "check" => {
            let flake_ref = rest.first().cloned().unwrap_or_else(|| ".".to_owned());
            NixCommandKind::FlakeCheck { flake_ref, all_systems, no_build }
        },
        [sub, rest @ ..] if sub == "build" => {
            let installables = if rest.is_empty() { vec![".".to_owned()] } else { rest.to_vec() };
            NixCommandKind::Build { installables, out_link, no_link }
        },
        _ => NixCommandKind::Other,
    };

    NixInvocation { nix_binary: first.clone(), store_uri, system_override, impure, kind }
}

fn scan_prefixed_symlinks(
    dir: &std::path::Path,
    prefix: &str,
    candidates: &mut Vec<std::path::PathBuf>,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<(), String> {
    assert_ne!(prefix, "");
    let candidates_before = candidates.len();
    if cancel.is_cancelled() {
        return Err(CANCELLED_ERROR.to_owned());
    }
    let dashed_prefix = format!("{prefix}-");
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.take(DIR_ENTRIES_MAX).flatten() {
            if cancel.is_cancelled() {
                return Err(CANCELLED_ERROR.to_owned());
            }
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if name_str == prefix || name_str.starts_with(&dashed_prefix) {
                candidates.push(entry.path());
            }
        }
    }
    assert!(candidates.len() <= candidates_before.saturating_add(DIR_ENTRIES_MAX));
    Ok(())
}

fn collect_result_symlinks(
    source: &std::path::Path,
    extra_link: Option<&str>,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<Vec<String>, String> {
    if let Some(link) = extra_link {
        assert_ne!(link, "");
    }
    if cancel.is_cancelled() {
        return Err(CANCELLED_ERROR.to_owned());
    }
    let mut found = Vec::new();
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();

    if let Some(link) = extra_link {
        let link_path = std::path::Path::new(link);
        let full_link =
            if link_path.is_absolute() { link_path.to_path_buf() } else { source.join(link_path) };
        if let (Some(parent), Some(link_name)) =
            (full_link.parent(), full_link.file_name().and_then(std::ffi::OsStr::to_str))
            && !link_name.is_empty()
        {
            scan_prefixed_symlinks(parent, link_name, &mut candidates, cancel)?;
        } else {
            candidates.push(full_link);
        }
    }

    scan_prefixed_symlinks(source, "result", &mut candidates, cancel)?;
    assert!(candidates.len() <= DIR_ENTRIES_MAX.saturating_mul(2));

    for candidate in candidates {
        if cancel.is_cancelled() {
            return Err(CANCELLED_ERROR.to_owned());
        }
        if found.len() >= CACHE_PUSH_ROOT_PATHS_MAX {
            break;
        }
        let Ok(target) = std::fs::read_link(&candidate) else {
            continue;
        };
        let target_str = target.to_string_lossy();
        if is_valid_store_path(&target_str) {
            found.push(target_str.into_owned());
        } else if let Ok(canonical) = std::fs::canonicalize(&candidate) {
            let canonical_str = canonical.to_string_lossy();
            if is_valid_store_path(&canonical_str) {
                found.push(canonical_str.into_owned());
            }
        }
    }
    found.sort();
    found.dedup();
    assert!(found.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    Ok(found)
}

async fn run_blocking_discovery<T, F>(
    label: &str,
    deadline: Option<tokio::time::Instant>,
    shutdown: &tokio_util::sync::CancellationToken,
    work: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&tokio_util::sync::CancellationToken) -> Result<T, String> + Send + 'static,
{
    assert_ne!(label, "");
    if shutdown.is_cancelled() {
        return Err(CANCELLED_ERROR.to_owned());
    }
    let cancel = shutdown.child_token();
    let cancel_on_drop = cancel.clone().drop_guard();
    let task_cancel = cancel.clone();
    let handle = tokio::task::spawn_blocking(move || work(&task_cancel));
    let timeout = async {
        match deadline {
            Some(at) => tokio::time::sleep_until(at).await,
            None => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        biased;
        () = shutdown.cancelled() => {
            drop(cancel_on_drop);
            Err(CANCELLED_ERROR.to_owned())
        },
        () = timeout => {
            drop(cancel_on_drop);
            Err(format!("{label} timed out"))
        },
        result = handle => {
            cancel_on_drop.disarm();
            result.map_err(|error| format!("{label}: {error}"))?
        },
    }
}

async fn collect_result_symlinks_async(
    source: &std::path::Path,
    extra_link: Option<&str>,
    deadline: Option<tokio::time::Instant>,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Vec<String>, String> {
    let source = source.to_path_buf();
    let extra_link = extra_link.map(str::to_owned);
    let result =
        run_blocking_discovery("scanning result symlinks", deadline, shutdown, move |cancel| {
            collect_result_symlinks(&source, extra_link.as_deref(), cancel)
        })
        .await;
    if let Ok(paths) = &result {
        assert!(paths.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    }
    result
}

fn partition_local_store_paths(
    checks: Vec<String>,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<(Vec<String>, Vec<String>), String> {
    assert!(checks.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    let total = checks.len();
    let mut present = Vec::new();
    let mut missing = Vec::new();
    for path in checks {
        if cancel.is_cancelled() {
            return Err(CANCELLED_ERROR.to_owned());
        }
        if std::fs::symlink_metadata(&path).is_ok() {
            present.push(path);
        } else {
            missing.push(path);
        }
    }
    assert_eq!(present.len().saturating_add(missing.len()), total);
    Ok((present, missing))
}

async fn kill_and_reap(child: &mut tokio::process::Child, group: Option<rustix::process::Pid>) {
    if let Some(group) = group {
        crate::process::signal_group(group, rustix::process::Signal::KILL);
    }
    drop(child.kill().await);
    drop(child.wait().await);
}

async fn read_bounded_stream<R: tokio::io::AsyncRead + Unpin>(
    stream: Option<R>,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), std::io::Error> {
    let Some(reader) = stream else {
        return Ok((Vec::new(), false));
    };
    let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX).saturating_add(1);
    let mut out = Vec::new();
    reader.take(limit).read_to_end(&mut out).await?;
    let truncated = out.len() > max_bytes;
    if truncated {
        out.truncate(max_bytes);
    }
    Ok((out, truncated))
}

pub(crate) async fn run_nix_capture(
    nix_binary: &str,
    args: &[String],
    cwd: &std::path::Path,
    env: &[(String, String)],
    max_stdout: usize,
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<(std::process::ExitStatus, Vec<u8>, String), String> {
    let mut command = tokio::process::Command::new(nix_binary);
    command
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    let mut child = crate::local_work::TrackedChild::spawn(&mut command)
        .map_err(|error| format!("failed to spawn {nix_binary}: {error}"))?;
    let group =
        child.id().and_then(|id| i32::try_from(id).ok()).and_then(rustix::process::Pid::from_raw);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let run_fut = async {
        let (stdout_res, stderr_res, status_res) = tokio::join!(
            read_bounded_stream(stdout, max_stdout),
            read_bounded_stream(stderr, STDERR_BYTES_MAX),
            child.wait(),
        );
        let (stdout_bytes, stdout_truncated) =
            stdout_res.map_err(|error| format!("reading {nix_binary} stdout: {error}"))?;
        if stdout_truncated {
            return Err(format!("{nix_binary} stdout exceeded {max_stdout} bytes"));
        }
        let stderr_text = stderr_res
            .map_or_default(|(bytes, _)| String::from_utf8_lossy(&bytes).trim().to_owned());
        let status = status_res.map_err(|error| format!("waiting for {nix_binary}: {error}"))?;
        Ok((status, stdout_bytes, stderr_text))
    };

    tokio::select! {
        biased;
        () = shutdown.cancelled() => {
            kill_and_reap(&mut child, group).await;
            Err("cancelled by worker shutdown".to_owned())
        },
        () = tokio::time::sleep(timeout) => {
            kill_and_reap(&mut child, group).await;
            Err(format!("{nix_binary} timed out after {}s", timeout.as_secs()))
        },
        result = run_fut => result,
    }
}

pub async fn discover_output_paths(
    source: &std::path::Path,
    command: &[String],
    env: &[(String, String)],
    nix_system: crate::NixSystem,
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Outputs, String> {
    if shutdown.is_cancelled() {
        return Err(CANCELLED_ERROR.to_owned());
    }
    let deadline = tokio::time::Instant::now().checked_add(timeout);
    let invocation = extract_nix_invocation(command);
    let mut paths = Vec::new();
    let mut absent = Vec::new();

    match &invocation.kind {
        NixCommandKind::FlakeCheck { flake_ref, all_systems, no_build } => {
            if *no_build {
                return Ok(Outputs { invocation, roots: Vec::new(), absent });
            }
            if flake_ref == "." {
                let flake_path = source.join(crate::config::FLAKE_FILE_NAME);
                let has_flake = run_blocking_discovery(
                    "checking flake file",
                    deadline,
                    shutdown,
                    move |cancel| {
                        if cancel.is_cancelled() {
                            return Err(CANCELLED_ERROR.to_owned());
                        }
                        Ok(std::fs::metadata(&flake_path).is_ok_and(|metadata| metadata.is_file()))
                    },
                )
                .await?;
                if !has_flake {
                    return Ok(Outputs { invocation, roots: Vec::new(), absent });
                }
            }
            let target_system =
                invocation.system_override.as_deref().unwrap_or(nix_system.as_str());
            let (attr, expr) = if *all_systems {
                (format!("{flake_ref}#checks"), ALL_SYSTEMS_CHECKS_OUTPUTS_APPLY_EXPR)
            } else {
                (format!("{flake_ref}#checks.{target_system}"), CHECKS_OUTPUTS_APPLY_EXPR)
            };
            let args = build_nix_args(
                "nix-command flakes",
                &["eval", "--json", "--no-write-lock-file"],
                invocation.impure,
                invocation.store_uri.as_deref(),
                &["--apply", expr],
                &[attr.as_str()],
            );

            let (status, stdout, stderr) = run_nix_capture(
                &invocation.nix_binary,
                &args,
                source,
                env,
                EVAL_OUTPUT_BYTES_MAX,
                timeout,
                shutdown,
            )
            .await?;
            if status.success() {
                let uses_custom_store = invocation.store_uri.is_some()
                    || env.iter().any(|(key, value)| {
                        key == "NIX_REMOTE"
                            && !value.is_empty()
                            && value != "daemon"
                            && value != "auto"
                    });
                let raw_paths: Vec<String> = serde_json::from_slice(&stdout)
                    .map_err(|error| format!("parsing nix eval output paths: {error}"))?;
                let mut checks: Vec<String> = raw_paths
                    .into_iter()
                    .filter(|path| is_valid_store_path(path))
                    .take(CACHE_PUSH_ROOT_PATHS_MAX)
                    .collect();
                checks.sort();
                checks.dedup();
                if uses_custom_store {
                    let store = invocation.store_uri.as_deref();
                    let binary = &invocation.nix_binary;
                    let present: std::collections::BTreeSet<String> =
                        query_available(binary, source, env, store, &checks, timeout, shutdown)
                            .await?
                            .into_iter()
                            .collect();
                    (paths, absent) = checks.into_iter().partition(|path| present.contains(path));
                } else {
                    (paths, absent) = run_blocking_discovery(
                        "checking local store outputs",
                        deadline,
                        shutdown,
                        move |cancel| partition_local_store_paths(checks, cancel),
                    )
                    .await?;
                }
            } else if !stderr.contains("does not provide attribute") {
                return Err(format!("nix eval checks outputs failed ({status}): {stderr}"));
            }
        },
        NixCommandKind::Build { installables, out_link, no_link } => {
            if !*no_link {
                paths.extend(
                    collect_result_symlinks_async(source, out_link.as_deref(), deadline, shutdown)
                        .await?,
                );
            }
            if paths.is_empty() && !installables.is_empty() {
                let args = build_nix_args(
                    "nix-command flakes",
                    &["path-info", "--json", "--no-write-lock-file"],
                    invocation.impure,
                    invocation.store_uri.as_deref(),
                    &[],
                    installables,
                );
                let (status, stdout, stderr) = run_nix_capture(
                    &invocation.nix_binary,
                    &args,
                    source,
                    env,
                    nix_cache_core::PATH_INFO_JSON_BYTES_MAX,
                    timeout,
                    shutdown,
                )
                .await?;
                if !status.success() {
                    return Err(format!(
                        "nix path-info on build outputs failed ({status}): {stderr}"
                    ));
                }
                for entry in nix_cache_core::parse_path_info_json(&stdout)? {
                    if paths.len() >= CACHE_PUSH_ROOT_PATHS_MAX {
                        break;
                    }
                    paths.push(entry.store_path);
                }
            }
        },
        NixCommandKind::Other => {
            paths.extend(collect_result_symlinks_async(source, None, deadline, shutdown).await?);
        },
    }

    paths.sort();
    paths.dedup();
    absent.sort();
    absent.dedup();
    assert!(paths.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    assert!(absent.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    Ok(Outputs { invocation, roots: paths, absent })
}

pub async fn query_closure_info(
    invocation: &NixInvocation,
    cwd: &std::path::Path,
    env: &[(String, String)],
    root_paths: &[String],
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Vec<LocalPathInfo>, String> {
    assert!(root_paths.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    if root_paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut merged: std::collections::BTreeMap<String, LocalPathInfo> =
        std::collections::BTreeMap::new();
    for batch in root_paths.chunks(PATH_INFO_ROOT_BATCH_MAX) {
        if shutdown.is_cancelled() {
            return Err("cancelled by worker shutdown".to_owned());
        }
        let args = build_nix_args(
            "nix-command",
            &["path-info", "--recursive", "--json"],
            false,
            invocation.store_uri.as_deref(),
            &[],
            batch,
        );

        let (status, stdout, stderr) = run_nix_capture(
            &invocation.nix_binary,
            &args,
            cwd,
            env,
            nix_cache_core::PATH_INFO_JSON_BYTES_MAX,
            timeout,
            shutdown,
        )
        .await?;
        if !status.success() {
            return Err(format!("nix path-info --recursive exited with {status}: {stderr}"));
        }
        for entry in nix_cache_core::parse_path_info_json(&stdout)? {
            if !merged.contains_key(&entry.store_path)
                && merged.len() >= CACHE_PUSH_CLOSURE_PATHS_MAX
            {
                return Err(format!(
                    "closure exceeded maximum {CACHE_PUSH_CLOSURE_PATHS_MAX} paths"
                ));
            }
            merged.entry(entry.store_path.clone()).or_insert(entry);
        }
    }
    assert!(merged.len() <= CACHE_PUSH_CLOSURE_PATHS_MAX);
    Ok(merged.into_values().collect())
}

pub async fn query_available(
    nix_binary: &str,
    cwd: &std::path::Path,
    env: &[(String, String)],
    store: Option<&str>,
    paths: &[String],
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Vec<String>, String> {
    assert!(paths.len() <= CACHE_PUSH_ROOT_PATHS_MAX);
    let program = std::path::Path::new(nix_binary).with_file_name("nix-store");
    let program = program.to_string_lossy().into_owned();
    let mut available = Vec::new();
    for batch in paths.chunks(PATH_INFO_ROOT_BATCH_MAX) {
        let mut args = vec!["--check-validity".to_owned(), "--print-invalid".to_owned()];
        if let Some(store) = store {
            args.extend(["--store".to_owned(), store.to_owned()]);
        }
        args.push("--".to_owned());
        args.extend(batch.iter().cloned());
        let (status, stdout, stderr) = run_nix_capture(
            &program,
            &args,
            cwd,
            env,
            nix_cache_core::PATH_INFO_JSON_BYTES_MAX,
            timeout,
            shutdown,
        )
        .await?;
        if !status.success() {
            return Err(format!("{program} --check-validity exited with {status}: {stderr}"));
        }
        let invalid = String::from_utf8_lossy(&stdout);
        let invalid: std::collections::BTreeSet<&str> = invalid.lines().collect();
        available.extend(batch.iter().filter(|path| !invalid.contains(path.as_str())).cloned());
    }
    Ok(available)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeState {
    Present,
    Pending { remaining_deps: usize },
    Dispatched,
    Completed,
}

struct ClosureDag {
    states: Vec<NodeState>,
    dependents: Vec<Vec<usize>>,
    ready: std::collections::BTreeSet<usize>,
    fallback_cursor: usize,
    remaining_to_dispatch: usize,
}

impl ClosureDag {
    fn build(closure: &[LocalPathInfo], missing: &[bool]) -> Self {
        assert!(closure.len() <= CACHE_PUSH_CLOSURE_PATHS_MAX);
        assert_eq!(closure.len(), missing.len());
        let count = closure.len();
        if count == 0 {
            return Self {
                states: Vec::new(),
                dependents: Vec::new(),
                ready: std::collections::BTreeSet::new(),
                fallback_cursor: 0,
                remaining_to_dispatch: 0,
            };
        }

        let mut basename_to_index: std::collections::BTreeMap<&str, usize> =
            std::collections::BTreeMap::new();
        for (index, entry) in closure.iter().enumerate() {
            let Some(basename) = entry.store_path.strip_prefix(nix_cache_core::NIX_STORE_PREFIX)
            else {
                continue;
            };
            let previous = basename_to_index.insert(basename, index);
            assert!(previous.is_none());
        }

        let mut in_degree = vec![0_usize; count];
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); count];
        for (node, entry) in closure.iter().enumerate() {
            if !missing[node] {
                continue;
            }
            for reference in &entry.references {
                let Some(&dep) = basename_to_index.get(reference.as_str()) else {
                    continue;
                };
                if dep == node || !missing[dep] {
                    continue;
                }
                dependents[dep].push(node);
                in_degree[node] += 1;
            }
        }

        let mut ready = std::collections::BTreeSet::new();
        let mut states = Vec::with_capacity(count);
        let mut remaining_to_dispatch = 0_usize;
        for (node, &degree) in in_degree.iter().enumerate() {
            if missing[node] {
                remaining_to_dispatch += 1;
                states.push(NodeState::Pending { remaining_deps: degree });
                if degree == 0 {
                    let inserted = ready.insert(node);
                    assert!(inserted);
                }
            } else {
                states.push(NodeState::Present);
            }
        }

        assert_eq!(states.len(), count);
        assert!(remaining_to_dispatch <= count);
        assert!(ready.len() <= remaining_to_dispatch);
        Self { states, dependents, ready, fallback_cursor: 0, remaining_to_dispatch }
    }

    fn for_missing(
        closure: &[LocalPathInfo],
        missing_set: &std::collections::BTreeSet<String>,
    ) -> Self {
        assert!(missing_set.len() <= closure.len());
        let missing: Vec<bool> =
            closure.iter().map(|entry| missing_set.contains(&entry.store_path)).collect();
        let dag = Self::build(closure, &missing);
        assert_eq!(dag.remaining_to_dispatch, missing_set.len());
        dag
    }

    fn next_ready(&mut self, in_flight: usize) -> Option<usize> {
        assert!(in_flight <= self.states.len());
        let node = if let Some(ready_node) = self.ready.pop_first() {
            assert_eq!(self.states[ready_node], NodeState::Pending { remaining_deps: 0 });
            ready_node
        } else if in_flight == 0 && self.remaining_to_dispatch > 0 {
            while self.fallback_cursor < self.states.len()
                && !matches!(self.states[self.fallback_cursor], NodeState::Pending { .. })
            {
                self.fallback_cursor += 1;
            }
            assert!(self.fallback_cursor < self.states.len());
            assert!(matches!(
                self.states[self.fallback_cursor],
                NodeState::Pending { remaining_deps } if remaining_deps > 0
            ));
            self.fallback_cursor
        } else {
            return None;
        };
        assert!(self.remaining_to_dispatch > 0);
        self.states[node] = NodeState::Dispatched;
        self.remaining_to_dispatch -= 1;
        Some(node)
    }

    fn mark_completed(&mut self, node: usize) {
        assert!(node < self.states.len());
        assert_eq!(self.states[node], NodeState::Dispatched);
        self.states[node] = NodeState::Completed;
        for &dependent in &self.dependents[node] {
            if let NodeState::Pending { remaining_deps } = &mut self.states[dependent] {
                assert!(*remaining_deps > 0);
                *remaining_deps -= 1;
                if *remaining_deps == 0 {
                    let inserted = self.ready.insert(dependent);
                    assert!(inserted);
                }
            }
        }
    }
}

struct TempFileGuard {
    path: std::path::PathBuf,
}

impl TempFileGuard {
    fn create(tmp_dir: &std::path::Path) -> Result<(Self, std::fs::File), std::io::Error> {
        let pid = std::process::id();
        for _ in 0..TEMP_ATTEMPTS_MAX {
            let seq = TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let candidate = tmp_dir.join(format!("garimpo-upload-{pid}-{seq}.nar.zst"));
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
                Ok(file) => return Ok((Self { path: candidate }, file)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "failed to allocate temporary upload file",
        ))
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

struct CompressedNar {
    temp_file: TempFileGuard,
    file_sha256: [u8; nix_cache_core::SHA256_BYTES],
    file_size: u64,
}

enum CompressChunk {
    Data(Vec<u8>),
    Finish,
}

fn compress_nar_blocking(
    tmp_dir: &std::path::Path,
    store_path: &str,
    expected_nar_sha256: [u8; nix_cache_core::SHA256_BYTES],
    expected_nar_size: u64,
    mut chunks: tokio::sync::mpsc::Receiver<CompressChunk>,
) -> Result<CompressedNar, String> {
    assert!(expected_nar_size > 0);
    assert!(expected_nar_size <= CACHE_NAR_UNCOMPRESSED_BYTES_MAX);
    let (file_guard, temp_file) = TempFileGuard::create(tmp_dir)
        .map_err(|error| format!("{store_path}: creating temporary upload file: {error}"))?;
    let writer = nix_cache_core::HashingWriter::new(temp_file, CACHE_NAR_BYTES_MAX);
    let mut encoder = zstd::stream::write::Encoder::new(writer, ZSTD_COMPRESSION_LEVEL)
        .map_err(|error| format!("{store_path}: initializing zstd encoder: {error}"))?;
    let mut nar_hasher = sha2::Sha256::new();
    let mut nar_size: u64 = 0;
    let mut finished = false;
    while let Some(item) = chunks.blocking_recv() {
        match item {
            CompressChunk::Data(chunk) => {
                assert_ne!(chunk.len(), 0);
                let count_u64 = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
                nar_size = nar_size.saturating_add(count_u64);
                if nar_size > expected_nar_size {
                    return Err(format!(
                        "{store_path}: dumped NAR exceeded expected size {expected_nar_size}"
                    ));
                }
                nar_hasher.update(&chunk);
                encoder
                    .write_all(&chunk)
                    .map_err(|error| format!("{store_path}: compressing NAR: {error}"))?;
            },
            CompressChunk::Finish => {
                finished = true;
                break;
            },
        }
    }
    if !finished {
        return Err(format!("{store_path}: NAR dump aborted before completion"));
    }
    let hashing_writer = encoder
        .finish()
        .map_err(|error| format!("{store_path}: finalizing zstd stream: {error}"))?;
    let (_file, file_sha256, file_size) = hashing_writer
        .finish()
        .map_err(|error| format!("{store_path}: flushing compressed NAR: {error}"))?;
    let computed_nar_sha256: [u8; nix_cache_core::SHA256_BYTES] = nar_hasher.finalize().into();
    if computed_nar_sha256 != expected_nar_sha256 || nar_size != expected_nar_size {
        return Err(format!(
            "{store_path}: dumped NAR hash/size did not match nix path-info metadata"
        ));
    }
    if file_size == 0 || file_size > CACHE_NAR_BYTES_MAX {
        return Err(format!("{store_path}: compressed NAR size {file_size} out of bounds"));
    }
    assert_eq!(nar_size, expected_nar_size);
    Ok(CompressedNar { temp_file: file_guard, file_sha256, file_size })
}

fn build_nix_args(
    experimental_features: &str,
    subcommand_args: &[&str],
    impure: bool,
    store_uri: Option<&str>,
    extra_args: &[&str],
    positional: &[impl AsRef<str>],
) -> Vec<String> {
    let capacity = 3
        + subcommand_args.len()
        + usize::from(impure)
        + store_uri.map_or(0, |_| 2)
        + extra_args.len()
        + positional.len();
    let mut args = Vec::with_capacity(capacity);
    args.push("--extra-experimental-features".to_owned());
    args.push(experimental_features.to_owned());
    args.extend(subcommand_args.iter().map(|arg| (*arg).to_owned()));
    if impure {
        args.push("--impure".to_owned());
    }
    if let Some(uri) = store_uri {
        args.push("--store".to_owned());
        args.push(uri.to_owned());
    }
    args.extend(extra_args.iter().map(|arg| (*arg).to_owned()));
    args.push("--".to_owned());
    args.extend(positional.iter().map(|arg| arg.as_ref().to_owned()));
    args
}

async fn select_until_shutdown_or_deadline<T>(
    shutdown: &tokio_util::sync::CancellationToken,
    deadline: tokio::time::Instant,
    store_path: &str,
    phase: &str,
    future: impl std::future::Future<Output = T>,
) -> Result<T, String> {
    tokio::select! {
        biased;
        () = shutdown.cancelled() => Err(CANCELLED_ERROR.to_owned()),
        () = tokio::time::sleep_until(deadline) => {
            Err(format!("{store_path}: {phase} timed out"))
        },
        res = future => Ok(res),
    }
}

async fn abort_dump_and_compress(
    chunk_tx: tokio::sync::mpsc::Sender<CompressChunk>,
    child: &mut tokio::process::Child,
    group: Option<rustix::process::Pid>,
    stderr_task: tokio::task::JoinHandle<Result<(Vec<u8>, bool), std::io::Error>>,
    compressor: tokio::task::JoinHandle<Result<CompressedNar, String>>,
) {
    drop(chunk_tx);
    kill_and_reap(child, group).await;
    stderr_task.abort();
    drop(stderr_task.await);
    drop(tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, compressor).await);
}

async fn dump_and_compress(
    nix_binary: &str,
    store_uri: Option<&str>,
    env: &[(String, String)],
    tmp_dir: &std::path::Path,
    info: &LocalPathInfo,
    deadline: tokio::time::Instant,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<CompressedNar, String> {
    assert!(info.nar_size > 0);
    assert!(info.nar_size <= CACHE_NAR_UNCOMPRESSED_BYTES_MAX);

    let args = build_nix_args(
        "nix-command",
        &["store", "dump-path"],
        false,
        store_uri,
        &[],
        &[info.store_path.as_str()],
    );
    let mut command = tokio::process::Command::new(nix_binary);
    command
        .args(&args)
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);

    let mut child = crate::local_work::TrackedChild::spawn(&mut command).map_err(|error| {
        format!("{}: failed to spawn '{nix_binary} store dump-path': {error}", info.store_path)
    })?;
    let group =
        child.id().and_then(|id| i32::try_from(id).ok()).and_then(rustix::process::Pid::from_raw);
    let mut stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| format!("{}: nix store dump-path missing stdout pipe", info.store_path))?;
    let stderr_pipe = child.stderr.take();
    let stderr_task = tokio::spawn(read_bounded_stream(stderr_pipe, STDERR_BYTES_MAX));

    let (chunk_tx, chunk_rx) = tokio::sync::mpsc::channel(UPLOAD_CHANNEL_BUFFER);
    let tmp_dir_owned = tmp_dir.to_path_buf();
    let store_path_owned = info.store_path.clone();
    let expected_nar_sha256 = info.nar_sha256;
    let expected_nar_size = info.nar_size;
    let compressor = tokio::task::spawn_blocking(move || {
        compress_nar_blocking(
            &tmp_dir_owned,
            &store_path_owned,
            expected_nar_sha256,
            expected_nar_size,
            chunk_rx,
        )
    });

    let mut buffer = vec![0_u8; DUMP_BUFFER_BYTES];
    let mut dumped_bytes: u64 = 0;
    let mut compressor_closed_early = false;
    loop {
        let read_res = match select_until_shutdown_or_deadline(
            shutdown,
            deadline,
            &info.store_path,
            "nix store dump-path",
            stdout_pipe.read(&mut buffer),
        )
        .await
        {
            Ok(res) => res,
            Err(error) => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err(error);
            },
        };
        let count = match read_res {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err(format!("{}: reading nix store dump-path: {error}", info.store_path));
            },
        };
        let count_u64 = u64::try_from(count).unwrap_or(u64::MAX);
        dumped_bytes = dumped_bytes.saturating_add(count_u64);
        if dumped_bytes > expected_nar_size {
            abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
            return Err(format!(
                "{}: dumped NAR exceeded expected size {expected_nar_size}",
                info.store_path
            ));
        }
        let sent = match select_until_shutdown_or_deadline(
            shutdown,
            deadline,
            &info.store_path,
            "compressing NAR",
            chunk_tx.send(CompressChunk::Data(buffer[..count].to_vec())),
        )
        .await
        {
            Ok(res) => res,
            Err(error) => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err(error);
            },
        };
        if sent.is_err() {
            compressor_closed_early = true;
            break;
        }
    }
    drop(stdout_pipe);

    if !compressor_closed_early {
        let finished = match select_until_shutdown_or_deadline(
            shutdown,
            deadline,
            &info.store_path,
            "finalizing compressed NAR",
            chunk_tx.send(CompressChunk::Finish),
        )
        .await
        {
            Ok(res) => res,
            Err(error) => {
                abort_dump_and_compress(chunk_tx, &mut child, group, stderr_task, compressor).await;
                return Err(error);
            },
        };
        drop(finished);
    }
    drop(chunk_tx);

    let status = match select_until_shutdown_or_deadline(
        shutdown,
        deadline,
        &info.store_path,
        "waiting for nix store dump-path",
        child.wait(),
    )
    .await
    {
        Ok(res) => res,
        Err(error) => {
            kill_and_reap(&mut child, group).await;
            stderr_task.abort();
            drop(stderr_task.await);
            drop(tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, compressor).await);
            return Err(error);
        },
    };
    let status = status.map_err(|error| {
        format!("{}: waiting for nix store dump-path: {error}", info.store_path)
    })?;
    let stderr = tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, stderr_task)
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(Result::ok)
        .map_or_default(|(bytes, _)| String::from_utf8_lossy(&bytes).trim().to_owned());
    if !status.success() {
        drop(tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, compressor).await);
        return Err(format!(
            "{}: nix store dump-path exited with {status}: {stderr}",
            info.store_path
        ));
    }

    let mut compressor = compressor;
    match select_until_shutdown_or_deadline(
        shutdown,
        deadline,
        &info.store_path,
        "finalizing compressed NAR",
        &mut compressor,
    )
    .await
    {
        Ok(res) => res.map_err(|error| format!("NAR dump/compress task failed: {error}"))?,
        Err(error) => {
            drop(tokio::time::timeout(COMPRESSOR_CLEANUP_WAIT, compressor).await);
            Err(error)
        },
    }
}

struct ReceiverStream<T> {
    receiver: tokio::sync::mpsc::Receiver<T>,
}

impl<T> tokio_stream::Stream for ReceiverStream<T> {
    type Item = T;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.receiver.poll_recv(context)
    }
}

const fn zstd_input() -> crate::proto::NarCompressionInput {
    crate::proto::NarCompressionInput {
        compression: Some(crate::proto::nar_compression_input::Compression::Zstd(())),
    }
}

async fn feed_nar<M: Send + 'static>(
    metadata: M,
    chunk: fn(Vec<u8>) -> M,
    store_path: String,
    mut file: tokio::fs::File,
    expected_file_size: u64,
    tx: tokio::sync::mpsc::Sender<M>,
    shutdown: tokio_util::sync::CancellationToken,
) {
    if tx.send(metadata).await.is_err() {
        return;
    }
    let mut buf = vec![0_u8; UPLOAD_NAR_CHUNK_BYTES];
    let mut chunks_sent: u32 = 0;
    let mut bytes_sent: u64 = 0;
    loop {
        if chunks_sent >= UPLOAD_NAR_CHUNKS_MAX {
            tracing::warn!(
                store_path,
                max_chunks = UPLOAD_NAR_CHUNKS_MAX,
                "aborting NAR upload stream after exceeding chunk limit"
            );
            return;
        }
        let read = tokio::select! {
            biased;
            () = shutdown.cancelled() => return,
            res = file.read(&mut buf) => res,
        };
        match read {
            Ok(0) => break,
            Ok(count) => {
                let count_u64 = u64::try_from(count).unwrap_or(u64::MAX);
                bytes_sent = bytes_sent.saturating_add(count_u64);
                if bytes_sent > expected_file_size {
                    tracing::warn!(
                        store_path,
                        bytes_sent,
                        expected_file_size,
                        "compressed NAR file grew past expected file_size while streaming"
                    );
                    return;
                }
                chunks_sent += 1;
                if tx.send(chunk(buf[..count].to_vec())).await.is_err() {
                    return;
                }
            },
            Err(error) => {
                tracing::warn!(
                    store_path,
                    %error,
                    "failed reading compressed NAR while streaming upload"
                );
                return;
            },
        }
    }
}

pub type MachineClient = crate::proto::machine_cache_service_client::MachineCacheServiceClient<
    tonic::transport::Channel,
>;

#[derive(Debug, Clone, Copy)]
pub enum Target<'target> {
    Job {
        client: &'target crate::agent::Client,
        cache: &'target str,
        job_id: i64,
        lease_id: i64,
    },
    Machine {
        client: &'target MachineClient,
        cache: &'target str,
        machine: &'target str,
        key: &'target SigningKey,
    },
}

#[derive(Clone)]
enum OwnedTarget {
    Job {
        client: crate::agent::Client,
        cache: std::sync::Arc<str>,
        job_id: i64,
        lease_id: i64,
    },
    Machine {
        client: MachineClient,
        cache: std::sync::Arc<str>,
        machine: std::sync::Arc<str>,
        key: std::sync::Arc<SigningKey>,
    },
}

impl OwnedTarget {
    fn from_target(target: Target<'_>) -> Self {
        match target {
            Target::Job { client, cache, job_id, lease_id } => Self::Job {
                client: client.clone(),
                cache: std::sync::Arc::from(cache),
                job_id,
                lease_id,
            },
            Target::Machine { client, cache, machine, key } => Self::Machine {
                client: client.clone(),
                cache: std::sync::Arc::from(cache),
                machine: std::sync::Arc::from(machine),
                key: std::sync::Arc::new(key.clone()),
            },
        }
    }

    fn as_target(&self) -> Target<'_> {
        match self {
            Self::Job { client, cache, job_id, lease_id } => {
                Target::Job { client, cache, job_id: *job_id, lease_id: *lease_id }
            },
            Self::Machine { client, cache, machine, key } => {
                Target::Machine { client, cache, machine, key }
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UploadOutcome {
    Created,
    AlreadyPresent,
}

impl Target<'_> {
    const fn cache(&self) -> &str {
        match self {
            Self::Job { cache, .. } | Self::Machine { cache, .. } => cache,
        }
    }

    const fn max_concurrency(&self) -> usize {
        match self {
            Self::Job { .. } => CACHE_PUSH_CONCURRENCY_MAX,
            Self::Machine { .. } => MACHINE_PUSH_CONCURRENCY_MAX,
        }
    }

    async fn query_missing(
        &self,
        store_paths: Vec<String>,
        timeout: std::time::Duration,
    ) -> Result<Vec<String>, String> {
        match *self {
            Self::Job { client, cache, job_id, lease_id } => {
                let mut request = tonic::Request::new(crate::proto::QueryMissingPathsRequest {
                    cache: cache.to_owned(),
                    store_paths,
                    job_id,
                    lease_id,
                });
                request.set_timeout(timeout);
                client
                    .clone()
                    .query_missing_paths(request)
                    .await
                    .map(|response| response.into_inner().missing_store_paths)
                    .map_err(|status| format!("QueryMissingPaths: {status}"))
            },
            Self::Machine { client, cache, machine, .. } => {
                let mut request = tonic::Request::new(crate::proto::QueryMachinePathsRequest {
                    cache: cache.to_owned(),
                    machine: machine.to_owned(),
                    store_paths,
                });
                request.set_timeout(timeout);
                client
                    .clone()
                    .query_machine_paths(request)
                    .await
                    .map(|response| response.into_inner().missing_store_paths)
                    .map_err(|status| format!("QueryMachinePaths: {status}"))
            },
        }
    }

    async fn upload(
        &self,
        info: &LocalPathInfo,
        compressed: &CompressedNar,
        timeout: std::time::Duration,
        shutdown: &tokio_util::sync::CancellationToken,
    ) -> Result<(UploadOutcome, u64), String> {
        match *self {
            Self::Job { client, cache, job_id, lease_id } => {
                let metadata = crate::proto::UploadNarMetadata {
                    cache: cache.to_owned(),
                    job_id,
                    lease_id,
                    store_path: info.store_path.clone(),
                    nar_sha256: info.nar_sha256.to_vec(),
                    nar_size: info.nar_size,
                    file_sha256: compressed.file_sha256.to_vec(),
                    file_size: compressed.file_size,
                    compression: Some(zstd_input()),
                    references: info.references.clone(),
                    deriver: info.deriver.clone(),
                    signatures: info.signatures.clone(),
                    ca: info.ca.clone(),
                };
                let first = crate::proto::UploadNarRequest {
                    payload: Some(crate::proto::upload_nar_request::Payload::Metadata(metadata)),
                };
                let chunk = |bytes| crate::proto::UploadNarRequest {
                    payload: Some(crate::proto::upload_nar_request::Payload::Chunk(bytes)),
                };
                let mut client = client.clone();
                let response = stream_nar(
                    first,
                    chunk,
                    info,
                    compressed,
                    timeout,
                    shutdown,
                    async move |request| client.upload_nar(request).await,
                )
                .await?;
                let uploaded = match response.outcome {
                    Some(crate::proto::upload_nar_response::Outcome::Created(())) => {
                        UploadOutcome::Created
                    },
                    Some(crate::proto::upload_nar_response::Outcome::AlreadyPresent(())) => {
                        UploadOutcome::AlreadyPresent
                    },
                    None => return Err(without_outcome(info)),
                };
                let bytes_received =
                    validate_bytes_received(info, response.bytes_received, compressed.file_size)?;
                Ok((uploaded, bytes_received))
            },
            Self::Machine { client, cache, machine, key } => {
                let Some(signature) = key.signature(info) else {
                    return Err(format!("{}: not signed by {}", info.store_path, key.name()));
                };
                let metadata = crate::proto::UploadMachineNarMetadata {
                    cache: cache.to_owned(),
                    machine: machine.to_owned(),
                    store_path: info.store_path.clone(),
                    nar_sha256: info.nar_sha256.to_vec(),
                    nar_size: info.nar_size,
                    file_sha256: compressed.file_sha256.to_vec(),
                    file_size: compressed.file_size,
                    compression: Some(zstd_input()),
                    references: info.references.clone(),
                    signature: signature.to_owned(),
                };
                let first = crate::proto::UploadMachineNarRequest {
                    payload: Some(crate::proto::upload_machine_nar_request::Payload::Metadata(
                        metadata,
                    )),
                };
                let chunk = |bytes| crate::proto::UploadMachineNarRequest {
                    payload: Some(crate::proto::upload_machine_nar_request::Payload::Chunk(bytes)),
                };
                let mut client = client.clone();
                let response = stream_nar(
                    first,
                    chunk,
                    info,
                    compressed,
                    timeout,
                    shutdown,
                    async move |request| client.upload_machine_nar(request).await,
                )
                .await?;
                let uploaded = match response.outcome {
                    Some(crate::proto::upload_machine_nar_response::Outcome::Created(())) => {
                        UploadOutcome::Created
                    },
                    Some(crate::proto::upload_machine_nar_response::Outcome::AlreadyPresent(
                        (),
                    )) => UploadOutcome::AlreadyPresent,
                    None => return Err(without_outcome(info)),
                };
                let bytes_received =
                    validate_bytes_received(info, response.bytes_received, compressed.file_size)?;
                Ok((uploaded, bytes_received))
            },
        }
    }
}

fn validate_bytes_received(
    info: &LocalPathInfo,
    bytes_received: u64,
    file_size: u64,
) -> Result<u64, String> {
    assert!(file_size > 0);
    assert!(file_size <= CACHE_NAR_BYTES_MAX);
    if bytes_received > file_size {
        return Err(format!(
            "{}: garimpo reported receiving {bytes_received} bytes for a {file_size}-byte NAR",
            info.store_path
        ));
    }
    Ok(bytes_received)
}

fn without_outcome(info: &LocalPathInfo) -> String {
    format!("{}: garimpo answered the upload without an outcome", info.store_path)
}

async fn stream_nar<M: Send + 'static, R>(
    first: M,
    chunk: fn(Vec<u8>) -> M,
    info: &LocalPathInfo,
    compressed: &CompressedNar,
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
    call: impl AsyncFnOnce(
        tonic::Request<ReceiverStream<M>>,
    ) -> Result<tonic::Response<R>, tonic::Status>,
) -> Result<R, String> {
    assert!(compressed.file_size > 0);
    assert!(compressed.file_size <= CACHE_NAR_BYTES_MAX);
    let file = tokio::fs::File::open(compressed.temp_file.path())
        .await
        .map_err(|error| format!("{}: opening compressed NAR: {error}", info.store_path))?;
    let (tx, receiver) = tokio::sync::mpsc::channel(UPLOAD_CHANNEL_BUFFER);
    let feeder = tokio::spawn(feed_nar(
        first,
        chunk,
        info.store_path.clone(),
        file,
        compressed.file_size,
        tx,
        shutdown.clone(),
    ));
    let mut request = tonic::Request::new(ReceiverStream { receiver });
    request.set_timeout(timeout);
    let outcome = tokio::select! {
        biased;
        () = shutdown.cancelled() => Err("cancelled by worker shutdown".to_owned()),
        response = call(request) => {
            response
                .map(tonic::Response::into_inner)
                .map_err(|status| format!("{}: upload: {status}", info.store_path))
        },
    };
    feeder.abort();
    drop(feeder.await);
    outcome
}

struct ByteBudgetState {
    committed_bytes: u64,
    in_flight_bytes: u64,
    cap_reached: bool,
}

struct ByteBudget {
    max_bytes: u64,
    state: std::sync::Mutex<ByteBudgetState>,
}

enum ReserveOutcome {
    Reserved(ByteReservation),
    CapReached { accounted_bytes: u64 },
    AlreadyCapped,
}

struct ByteReservation {
    budget: std::sync::Arc<ByteBudget>,
    reserved: u64,
    settled: bool,
}

impl ByteBudget {
    fn new(max_bytes: u64) -> Self {
        assert!(max_bytes > 0);
        Self {
            max_bytes,
            state: std::sync::Mutex::new(ByteBudgetState {
                committed_bytes: 0,
                in_flight_bytes: 0,
                cap_reached: false,
            }),
        }
    }

    const fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    fn is_cap_reached(&self) -> bool {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).cap_reached
    }

    fn in_flight_bytes(&self) -> u64 {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).in_flight_bytes
    }

    fn try_reserve(self: &std::sync::Arc<Self>, file_size: u64) -> ReserveOutcome {
        assert!(file_size > 0);
        let mut guard = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let accounted = guard.committed_bytes.saturating_add(guard.in_flight_bytes);
        assert!(accounted <= self.max_bytes);
        if guard.cap_reached {
            return ReserveOutcome::AlreadyCapped;
        }
        let projected = accounted.saturating_add(file_size);
        if projected > self.max_bytes {
            guard.cap_reached = true;
            return ReserveOutcome::CapReached { accounted_bytes: accounted };
        }
        guard.in_flight_bytes += file_size;
        assert!(guard.committed_bytes + guard.in_flight_bytes <= self.max_bytes);
        ReserveOutcome::Reserved(ByteReservation {
            budget: std::sync::Arc::clone(self),
            reserved: file_size,
            settled: false,
        })
    }
}

impl ByteReservation {
    fn commit(mut self, bytes_received: u64) {
        assert!(!self.settled);
        assert!(bytes_received <= self.reserved);
        let mut guard = self.budget.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(guard.in_flight_bytes >= self.reserved);
        guard.in_flight_bytes -= self.reserved;
        guard.committed_bytes += bytes_received;
        assert!(guard.committed_bytes <= self.budget.max_bytes);
        assert!(guard.committed_bytes + guard.in_flight_bytes <= self.budget.max_bytes);
        self.settled = true;
    }
}

impl Drop for ByteReservation {
    fn drop(&mut self) {
        if !self.settled {
            let mut guard =
                self.budget.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            assert!(guard.in_flight_bytes >= self.reserved);
            guard.in_flight_bytes -= self.reserved;
            self.settled = true;
        }
    }
}

enum PathPushResult {
    Completed { outcome: UploadOutcome, bytes_received: u64 },
    ByteCapReached,
}

enum SchedulerState {
    Running,
    ByteCapReached,
    Aborting(String),
}

impl SchedulerState {
    const fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }

    const fn is_aborting(&self) -> bool {
        matches!(self, Self::Aborting(_))
    }

    fn abort(&mut self, error: String, cancel: &tokio_util::sync::CancellationToken) {
        if !self.is_aborting() {
            *self = Self::Aborting(error);
        }
        cancel.cancel();
    }
}

async fn push_missing_closure<F, Fut>(
    closure: &[LocalPathInfo],
    missing_set: &std::collections::BTreeSet<String>,
    max_concurrency: usize,
    max_bytes: u64,
    deadline: tokio::time::Instant,
    shutdown: &tokio_util::sync::CancellationToken,
    mut run_path: F,
) -> Result<PushSummary, String>
where
    F: FnMut(
        usize,
        LocalPathInfo,
        std::sync::Arc<ByteBudget>,
        tokio::time::Instant,
        tokio_util::sync::CancellationToken,
    ) -> Fut,
    Fut: std::future::Future<Output = Result<PathPushResult, String>> + Send + 'static,
{
    assert!(closure.len() <= CACHE_PUSH_CLOSURE_PATHS_MAX);
    assert!(max_concurrency > 0);
    assert!(max_concurrency <= CACHE_PUSH_CLOSURE_PATHS_MAX);
    assert!(max_bytes > 0);
    let mut summary = PushSummary {
        root_paths: 0,
        closure_paths: closure.len(),
        missing_paths: missing_set.len(),
        uploaded: 0,
        already_present: 0,
        bytes_uploaded: 0,
    };
    if missing_set.is_empty() {
        return Ok(summary);
    }
    if shutdown.is_cancelled() {
        return Err("cancelled by worker shutdown".to_owned());
    }
    if tokio::time::Instant::now() >= deadline {
        return Err("cache push deadline exceeded".to_owned());
    }

    let mut dag = ClosureDag::for_missing(closure, missing_set);
    let budget = std::sync::Arc::new(ByteBudget::new(max_bytes));
    let cancel = shutdown.child_token();
    let mut tasks = tokio::task::JoinSet::new();
    let mut state = SchedulerState::Running;
    let iterations_max = missing_set.len() + 2;

    for _ in 0..iterations_max {
        while state.is_running() && tasks.len() < max_concurrency {
            if shutdown.is_cancelled() {
                state.abort("cancelled by worker shutdown".to_owned(), &cancel);
                break;
            }
            if budget.is_cap_reached() {
                state = SchedulerState::ByteCapReached;
                break;
            }
            if tokio::time::Instant::now() >= deadline {
                state.abort("cache push deadline exceeded".to_owned(), &cancel);
                break;
            }
            let Some(node) = dag.next_ready(tasks.len()) else {
                break;
            };
            let fut = run_path(
                node,
                closure[node].clone(),
                std::sync::Arc::clone(&budget),
                deadline,
                cancel.clone(),
            );
            tasks.spawn(async move { (node, fut.await) });
        }

        if tasks.is_empty() {
            break;
        }

        let joined = tokio::select! {
            biased;
            () = shutdown.cancelled(), if !state.is_aborting() => {
                state.abort("cancelled by worker shutdown".to_owned(), &cancel);
                continue;
            },
            () = tokio::time::sleep_until(deadline), if !state.is_aborting() => {
                state.abort("cache push deadline exceeded".to_owned(), &cancel);
                continue;
            },
            joined = tasks.join_next() => joined,
        };

        let Some(joined) = joined else {
            break;
        };
        match joined {
            Ok((node, Ok(PathPushResult::Completed { outcome, bytes_received }))) => {
                match outcome {
                    UploadOutcome::Created => summary.uploaded += 1,
                    UploadOutcome::AlreadyPresent => summary.already_present += 1,
                }
                summary.bytes_uploaded = summary.bytes_uploaded.saturating_add(bytes_received);
                dag.mark_completed(node);
            },
            Ok((_node, Ok(PathPushResult::ByteCapReached))) => {
                if state.is_running() {
                    state = SchedulerState::ByteCapReached;
                }
            },
            Ok((_node, Err(error))) => {
                state.abort(error, &cancel);
            },
            Err(join_error) => {
                state.abort(format!("cache push task failed: {join_error}"), &cancel);
            },
        }
    }

    assert!(tasks.is_empty());
    assert_eq!(budget.in_flight_bytes(), 0);
    match state {
        SchedulerState::Aborting(error) => Err(error),
        SchedulerState::Running => {
            assert_eq!(dag.remaining_to_dispatch, 0);
            assert_eq!(summary.uploaded + summary.already_present, summary.missing_paths);
            assert!(summary.missing_paths <= summary.closure_paths);
            assert!(summary.bytes_uploaded <= max_bytes);
            Ok(summary)
        },
        SchedulerState::ByteCapReached => {
            assert!(summary.uploaded + summary.already_present <= summary.missing_paths);
            assert!(summary.missing_paths <= summary.closure_paths);
            assert!(summary.bytes_uploaded <= max_bytes);
            Ok(summary)
        },
    }
}

pub async fn push_closure(
    target: Target<'_>,
    invocation: &NixInvocation,
    env: &[(String, String)],
    tmp_dir: &std::path::Path,
    closure: &[LocalPathInfo],
    timeout: std::time::Duration,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<PushSummary, String> {
    assert!(closure.len() <= CACHE_PUSH_CLOSURE_PATHS_MAX);
    let summary = PushSummary { closure_paths: closure.len(), ..PushSummary::default() };
    if closure.is_empty() {
        return Ok(summary);
    }

    let deadline = tokio::time::Instant::now() + timeout;
    let mut missing_set = std::collections::BTreeSet::new();
    for batch in closure.chunks(QUERY_MISSING_PATHS_BATCH_MAX) {
        if shutdown.is_cancelled() {
            return Err("cancelled by worker shutdown".to_owned());
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("cache push deadline exceeded while asking for missing paths".to_owned());
        }
        let batch_paths: std::collections::BTreeSet<&str> =
            batch.iter().map(|entry| entry.store_path.as_str()).collect();
        let query = target.query_missing(
            batch.iter().map(|entry| entry.store_path.clone()).collect(),
            remaining.min(crate::agent::RPC_TIMEOUT),
        );
        let missing = tokio::select! {
            biased;
            () = shutdown.cancelled() => return Err("cancelled by worker shutdown".to_owned()),
            missing = query => missing?,
        };
        for path in missing {
            if batch_paths.contains(path.as_str()) {
                missing_set.insert(path);
            }
        }
    }

    if missing_set.is_empty() {
        return Ok(summary);
    }

    let max_concurrency = target.max_concurrency();
    let owned_target = OwnedTarget::from_target(target);
    let nix_binary_shared: std::sync::Arc<str> =
        std::sync::Arc::from(invocation.nix_binary.as_str());
    let store_uri_shared: Option<std::sync::Arc<str>> =
        invocation.store_uri.as_deref().map(std::sync::Arc::from);
    let env_shared: std::sync::Arc<[(String, String)]> = std::sync::Arc::from(env);
    let tmp_dir_shared: std::sync::Arc<std::path::Path> = std::sync::Arc::from(tmp_dir);

    push_missing_closure(
        closure,
        &missing_set,
        max_concurrency,
        CACHE_PUSH_BYTES_MAX,
        deadline,
        shutdown,
        |_node, info, budget, task_deadline, cancel| {
            let target = owned_target.clone();
            let nix_binary = std::sync::Arc::clone(&nix_binary_shared);
            let store_uri = store_uri_shared.clone();
            let env = std::sync::Arc::clone(&env_shared);
            let tmp_dir = std::sync::Arc::clone(&tmp_dir_shared);
            async move {
                if budget.is_cap_reached() {
                    return Ok(PathPushResult::ByteCapReached);
                }
                let compressed = dump_and_compress(
                    &nix_binary,
                    store_uri.as_deref(),
                    &env,
                    &tmp_dir,
                    &info,
                    task_deadline,
                    &cancel,
                )
                .await?;

                let reservation = match budget.try_reserve(compressed.file_size) {
                    ReserveOutcome::Reserved(reservation) => reservation,
                    ReserveOutcome::CapReached { accounted_bytes } => {
                        tracing::warn!(
                            cache = target.as_target().cache(),
                            bytes_uploaded = accounted_bytes,
                            next_file_size = compressed.file_size,
                            max_bytes = budget.max_bytes(),
                            "stopping cache push after reaching per-run byte cap"
                        );
                        drop(compressed);
                        return Ok(PathPushResult::ByteCapReached);
                    },
                    ReserveOutcome::AlreadyCapped => {
                        drop(compressed);
                        return Ok(PathPushResult::ByteCapReached);
                    },
                };

                let remaining =
                    task_deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining.is_zero() {
                    drop(compressed);
                    return Err("cache push deadline exceeded".to_owned());
                }
                let (outcome, bytes_received) = target
                    .as_target()
                    .upload(&info, &compressed, remaining.min(UPLOAD_SINGLE_NAR_TIMEOUT), &cancel)
                    .await?;
                drop(compressed);

                reservation.commit(bytes_received);
                Ok(PathPushResult::Completed { outcome, bytes_received })
            }
        },
    )
    .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub outputs: Outputs,
    pub closure: Vec<LocalPathInfo>,
}

pub async fn find_built(
    source: &std::path::Path,
    command: &[String],
    env: &[(String, String)],
    nix_system: crate::NixSystem,
    limits: Limits,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<Built, String> {
    let outputs =
        discover_output_paths(source, command, env, nix_system, limits.discovery, shutdown).await?;
    let closure = query_closure_info(
        &outputs.invocation,
        source,
        env,
        &outputs.roots,
        limits.path_info,
        shutdown,
    )
    .await?;
    Ok(Built { outputs, closure })
}

pub async fn push_job_outputs(
    target: Target<'_>,
    tmp_dir: &std::path::Path,
    env: &[(String, String)],
    built: Built,
    upstream_keys: UpstreamKeys,
    machines: crate::machines::Machines,
    logs: &crate::upload::Sender,
    shutdown: &tokio_util::sync::CancellationToken,
) -> Result<PushSummary, String> {
    let started = tokio::time::Instant::now();
    let cache = target.cache();
    let Built { outputs, closure } = built;
    if outputs.roots.is_empty() {
        tracing::debug!(cache, "no built Nix store outputs discovered to push");
        return Ok(PushSummary::default());
    }
    let closure_paths = closure.len();
    let (ours, upstream, from_machines) = tokio::task::spawn_blocking(move || {
        let (upstream, rest): (Vec<_>, Vec<_>) =
            closure.into_iter().partition(|info| upstream_keys.signed(info));
        let (from_machines, ours): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|info| machines.builder(info).is_some());
        (ours, upstream, from_machines)
    })
    .await
    .map_err(|error| format!("checking the signatures of the closure: {error}"))?;
    let upstream_bytes =
        upstream.iter().fold(0_u64, |total, info| total.saturating_add(info.nar_size));
    if !upstream.is_empty() {
        logs.system(&format!(
            "left {} of {closure_paths} closure paths ({upstream_bytes} bytes unpacked) to the \
             upstream caches that sign them",
            upstream.len(),
        ))
        .await;
    }
    if !from_machines.is_empty() {
        logs.system(&format!(
            "kept {} of {closure_paths} closure paths out of cache `{cache}`, because a machine \
             built them",
            from_machines.len(),
        ))
        .await;
    }
    let mut summary = push_closure(
        target,
        &outputs.invocation,
        env,
        tmp_dir,
        &ours,
        CACHE_PUSH_TOTAL_TIMEOUT,
        shutdown,
    )
    .await?;
    summary.root_paths = outputs.roots.len();
    summary.closure_paths = closure_paths;
    tracing::info!(
        cache,
        root_paths = summary.root_paths,
        closure_paths,
        upstream_paths = upstream.len(),
        upstream_bytes,
        machine_paths = from_machines.len(),
        missing_paths = summary.missing_paths,
        uploaded = summary.uploaded,
        already_present = summary.already_present,
        bytes_uploaded = summary.bytes_uploaded,
        elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "finished pushing trusted build outputs to garimpo cache"
    );
    Ok(summary)
}

#[cfg(test)]
mod tests {
    #[test]
    fn extracts_nix_invocations_and_flags() {
        let to_vec = |items: &[&str]| -> Vec<String> {
            items.iter().map(|item| (*item).to_owned()).collect()
        };

        let check =
            crate::cache_push::extract_nix_invocation(&to_vec(&["nix", "flake", "check", "-L"]));
        assert_eq!(check.nix_binary, "nix");
        assert_eq!(check.store_uri, None);
        assert!(!check.impure);
        assert_eq!(
            check.kind,
            crate::cache_push::NixCommandKind::FlakeCheck {
                flake_ref: ".".to_owned(),
                all_systems: false,
                no_build: false,
            }
        );

        let check_store = crate::cache_push::extract_nix_invocation(&to_vec(&[
            "/usr/bin/nix",
            "--extra-experimental-features",
            "nix-command flakes",
            "--store",
            "local?root=/tmp/store",
            "--system",
            "aarch64-linux",
            "flake",
            "check",
            "--impure",
            "--all-systems",
            "path:/repo",
        ]));
        assert_eq!(check_store.nix_binary, "/usr/bin/nix");
        assert_eq!(check_store.store_uri.as_deref(), Some("local?root=/tmp/store"));
        assert_eq!(check_store.system_override.as_deref(), Some("aarch64-linux"));
        assert!(check_store.impure);
        assert_eq!(
            check_store.kind,
            crate::cache_push::NixCommandKind::FlakeCheck {
                flake_ref: "path:/repo".to_owned(),
                all_systems: true,
                no_build: false,
            }
        );

        let build = crate::cache_push::extract_nix_invocation(&to_vec(&[
            "nix",
            "build",
            "--no-link",
            "--option",
            "cores",
            "4",
            ".#pkg-a",
            ".#pkg-b",
        ]));
        assert_eq!(
            build.kind,
            crate::cache_push::NixCommandKind::Build {
                installables: vec![".#pkg-a".to_owned(), ".#pkg-b".to_owned()],
                out_link: None,
                no_link: true,
            }
        );

        let custom = crate::cache_push::extract_nix_invocation(&to_vec(&["sh", "-c", "echo hi"]));
        assert_eq!(custom.kind, crate::cache_push::NixCommandKind::Other);
    }

    #[test]
    fn parses_nix_sha256_and_path_info_json() {
        let sri = crate::cache_push::parse_nix_sha256(
            "sha256-2YjOZTu1MluoemW2sMy0G66cRByuESq6cFhoBwUjHUY=",
        )
        .unwrap();
        let hex = crate::cache_push::parse_nix_sha256(
            "sha256:d988ce653bb5325ba87a65b6b0ccb41bae9c441cae112aba7058680705231d46",
        )
        .unwrap();
        let nix32 = crate::cache_push::parse_nix_sha256(
            "sha256:0ihx4c2hfs2qf2x2l4df3i29rbhvnk6b1dk5gal5ncmm7djwx26r",
        )
        .unwrap();
        assert_eq!(sri, hex);
        assert_eq!(hex, nix32);
        assert!(crate::cache_push::parse_nix_sha256("md5:1234").is_err());

        let object_json = r#"{
          "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-public.key": {
            "ca": "fixed:sha256:0fji0xbsfjakywwcnjihgjhq665qbfr3i2rvsjn9cgvva50br23w",
            "deriver": "/nix/store/a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-public.drv",
            "narHash": "sha256-1LFFAsSrmQ2+xUpkvrBAUOhZdiXB1VC/9NTG64W4DoE=",
            "narSize": 168,
            "references": [
              "/nix/store/qyfvmac9czhy8iw3iwyx12525y1xyck3-dep-b",
              "/nix/store/2al3w435kf5zd3b46yspkwg0vbkabcyb-dep-a"
            ],
            "signatures": []
          }
        }"#;
        let parsed = crate::cache_push::parse_path_info_json(object_json.as_bytes()).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed[0].deriver.as_deref(),
            Some("a0vh50w9ip1s4z2ps7vdmpsh9jks6dpi-public.drv")
        );
        assert_eq!(
            parsed[0].references,
            ["2al3w435kf5zd3b46yspkwg0vbkabcyb-dep-a", "qyfvmac9czhy8iw3iwyx12525y1xyck3-dep-b",]
        );
    }

    #[test]
    fn leaves_only_paths_with_a_valid_upstream_signature() {
        let json = r#"{
          "/nix/store/4r0d1hm8458zz59xrh22ga2p0nkwvbpy-libunistring-1.4.2": {
            "narHash": "sha256-wJI1qF5J46evpvQfpHHWCFJwGkjIRaQL3/u8n93rX6I=",
            "narSize": 2083096,
            "references": ["/nix/store/4r0d1hm8458zz59xrh22ga2p0nkwvbpy-libunistring-1.4.2"],
            "signatures": ["SIGNATURE"]
          }
        }"#;
        let signature = concat!(
            "cache.nixos.org-1:8+gSZ1D1G6LWik2PTPsdY9KH2rtddjxrxLpCXmJoiT9VTRclqm8uOflp",
            "JZasmjau8aD/nK47YONrcyuPpXWOAA==",
        );
        let keys = |texts: &[&str]| {
            let texts: Vec<String> = texts.iter().map(|text| (*text).to_owned()).collect();
            crate::cache_push::UpstreamKeys::parse(&texts)
        };
        let nixos = "cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY=";
        let closure = |signature: &str| {
            let json = json.replace("SIGNATURE", signature);
            crate::cache_push::parse_path_info_json(json.as_bytes()).unwrap()
        };
        let left = |closure: &[crate::cache_push::LocalPathInfo],
                    keys: crate::cache_push::UpstreamKeys| {
            let signed = closure.iter().filter(|info| keys.signed(info));
            signed.fold((0, 0), |(count, bytes), info| (count + 1, bytes + info.nar_size))
        };
        let signed = closure(signature);
        assert_eq!(left(&signed, keys(&[nixos])), (1, 2_083_096));
        assert_eq!(left(&signed, keys(&["broken", nixos])), (1, 2_083_096));
        assert_eq!(left(&signed, keys(&[])), (0, 0));
        assert_eq!(left(&signed, keys(&[&nixos.replace("org-1", "org-2")])), (0, 0));
        assert_eq!(left(&closure(&signature.replace("8+gS", "8+gT")), keys(&[nixos])), (0, 0));
        assert_eq!(left(&closure("cache.nixos.org-1:forged"), keys(&[nixos])), (0, 0));

        let tampered = |change: fn(&mut crate::cache_push::LocalPathInfo)| {
            let mut closure = signed.clone();
            change(&mut closure[0]);
            left(&closure, keys(&[nixos]))
        };
        assert_eq!(tampered(|info| info.nar_sha256[0] ^= 1), (0, 0));
        assert_eq!(tampered(|info| info.nar_size += 1), (0, 0));
        assert_eq!(tampered(|info| info.references.clear()), (0, 0));
        assert_eq!(tampered(|info| info.store_path.push('3')), (0, 0));
    }

    fn make_writable(path: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt as _;

        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return;
        };
        if meta.file_type().is_symlink() {
            return;
        }
        let mut perms = meta.permissions();
        let mode = perms.mode();
        let next = if meta.is_dir() { mode | 0o700 } else { mode | 0o200 };
        if next != mode {
            perms.set_mode(next);
            drop(std::fs::set_permissions(path, perms));
        }
        if meta.is_dir()
            && let Ok(entries) = std::fs::read_dir(path)
        {
            for entry in entries.flatten() {
                make_writable(&entry.path());
            }
        }
    }

    #[tokio::test]
    async fn discovers_queries_closure_and_dumps_zstd_nar_from_real_nix_store() {
        use sha2::Digest as _;
        use std::io::Write as _;

        let root = std::env::temp_dir()
            .join(format!("garimpo-worker-cache-push-{}", uuid::Uuid::new_v4()));
        let store_root = root.join("store");
        let work_dir = root.join("src");
        let tmp_dir = root.join("tmp");
        let home_dir = root.join("home");
        let state_dir = root.join("nix-state");
        let log_dir = root.join("nix-log");
        let xdg_dir = root.join("xdg");
        for dir in [&store_root, &work_dir, &tmp_dir, &home_dir, &state_dir, &log_dir, &xdg_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }

        let leaf_path = "/nix/store/11111111111111111111111111111111-worker-leaf";
        let root_path = "/nix/store/22222222222222222222222222222222-worker-root";
        let store_nix_dir = store_root.join("nix").join("store");
        let leaf_dir = store_nix_dir.join(leaf_path.strip_prefix("/nix/store/").unwrap());
        let root_dir = store_nix_dir.join(root_path.strip_prefix("/nix/store/").unwrap());
        std::fs::create_dir_all(&leaf_dir).unwrap();
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::write(leaf_dir.join("leaf.txt"), b"worker leaf payload\n").unwrap();
        std::fs::write(root_dir.join("root.txt"), format!("depends on {leaf_path}\n")).unwrap();

        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let env = vec![
            ("PATH".to_owned(), runtime.path),
            ("HOME".to_owned(), home_dir.to_string_lossy().into_owned()),
            ("NIX_STATE_DIR".to_owned(), state_dir.to_string_lossy().into_owned()),
            ("NIX_LOG_DIR".to_owned(), log_dir.to_string_lossy().into_owned()),
            ("XDG_CACHE_HOME".to_owned(), xdg_dir.to_string_lossy().into_owned()),
        ];

        let dump = |dir: &std::path::Path| -> (Vec<u8>, String) {
            let out = std::process::Command::new("nix-store")
                .args(["--dump", dir.to_str().unwrap()])
                .env_clear()
                .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "nix-store --dump: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let digest: [u8; 32] = sha2::Sha256::digest(&out.stdout).into();
            let mut hex = String::with_capacity(64);
            for byte in digest {
                use std::fmt::Write as _;
                write!(hex, "{byte:02x}").unwrap();
            }
            (out.stdout, hex)
        };
        let (leaf_nar, leaf_hex) = dump(&leaf_dir);
        let (root_nar, root_hex) = dump(&root_dir);

        let store_uri = format!("local?root={}", store_root.to_string_lossy());
        let reg = format!(
            "{leaf_path}\n{leaf_hex}\n{}\n\n0\n{root_path}\n{root_hex}\n{}\n\n1\n{leaf_path}\n",
            leaf_nar.len(),
            root_nar.len(),
        );
        let mut child = std::process::Command::new("nix-store")
            .args(["--store", &store_uri, "--register-validity", "--reregister", "--hash-given"])
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(reg.as_bytes()).unwrap();
        let reg_out = child.wait_with_output().unwrap();
        assert!(
            reg_out.status.success(),
            "register-validity: {}",
            String::from_utf8_lossy(&reg_out.stderr)
        );

        std::os::unix::fs::symlink(root_path, work_dir.join("result")).unwrap();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let command = vec![
            "nix".to_owned(),
            "build".to_owned(),
            "--store".to_owned(),
            store_uri.clone(),
            ".#default".to_owned(),
        ];
        let limits = crate::cache_push::Limits::JOB;
        let crate::cache_push::Outputs { invocation, roots, absent } =
            crate::cache_push::discover_output_paths(
                &work_dir,
                &command,
                &env,
                crate::NixSystem::X86_64Linux,
                limits.discovery,
                &shutdown,
            )
            .await
            .unwrap();
        assert_eq!(roots, vec![root_path]);
        assert_eq!(absent, Vec::<String>::new());

        let closure = crate::cache_push::query_closure_info(
            &invocation,
            &work_dir,
            &env,
            &roots,
            limits.path_info,
            &shutdown,
        )
        .await
        .unwrap();
        assert_eq!(closure.len(), 2);
        assert_eq!(closure[0].store_path, leaf_path);
        assert_eq!(closure[0].references, Vec::<String>::new());
        assert_eq!(closure[1].store_path, root_path);
        assert_eq!(closure[1].references, vec!["11111111111111111111111111111111-worker-leaf"]);

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        let compressed = crate::cache_push::dump_and_compress(
            &invocation.nix_binary,
            invocation.store_uri.as_deref(),
            &env,
            &tmp_dir,
            &closure[1],
            deadline,
            &shutdown,
        )
        .await
        .unwrap();
        let temp_path = compressed.temp_file.path().to_path_buf();
        let zst_bytes = std::fs::read(&temp_path).unwrap();
        assert_eq!(u64::try_from(zst_bytes.len()).unwrap(), compressed.file_size);
        let zst_digest: [u8; 32] = sha2::Sha256::digest(&zst_bytes).into();
        assert_eq!(zst_digest, compressed.file_sha256);
        let decoded = zstd::stream::decode_all(zst_bytes.as_slice()).unwrap();
        assert_eq!(decoded, root_nar);
        drop(compressed);
        assert!(!temp_path.exists());

        let cancelled = tokio_util::sync::CancellationToken::new();
        cancelled.cancel();
        let cancelled_res = crate::cache_push::dump_and_compress(
            &invocation.nix_binary,
            invocation.store_uri.as_deref(),
            &env,
            &tmp_dir,
            &closure[1],
            deadline,
            &cancelled,
        )
        .await;
        assert!(cancelled_res.is_err());
        assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0);

        make_writable(&root);
        drop(std::fs::remove_dir_all(&root));
    }

    #[test]
    fn orders_closure_dependencies_before_dependents_including_self_refs_and_cycles() {
        let make = |path: &str, refs: &[&str]| crate::cache_push::LocalPathInfo {
            store_path: path.to_owned(),
            nar_sha256: [1_u8; 32],
            nar_size: 16,
            references: refs.iter().map(|item| (*item).to_owned()).collect(),
            deriver: None,
            signatures: Vec::new(),
            ca: None,
        };
        let root_base = "00000000000000000000000000000000-root";
        let mid_base = "mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm-mid";
        let leaf_base = "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz-leaf";
        let closure = vec![
            make(&format!("/nix/store/{root_base}"), &[root_base, mid_base, leaf_base]),
            make(&format!("/nix/store/{mid_base}"), &[leaf_base]),
            make(&format!("/nix/store/{leaf_base}"), &[leaf_base]),
        ];
        let drain_all = |items: &[crate::cache_push::LocalPathInfo]| {
            let missing: std::collections::BTreeSet<String> =
                items.iter().map(|entry| entry.store_path.clone()).collect();
            let mut dag = crate::cache_push::ClosureDag::for_missing(items, &missing);
            let mut ordered = Vec::with_capacity(items.len());
            for _ in 0..items.len() {
                let Some(node) = dag.next_ready(0) else {
                    break;
                };
                ordered.push(node);
                dag.mark_completed(node);
            }
            assert_eq!(dag.remaining_to_dispatch, 0);
            assert_eq!(ordered.len(), items.len());
            ordered
        };
        let order = drain_all(&closure);
        assert_eq!(order, vec![2, 1, 0]);

        let cyc_a = "11111111111111111111111111111111-a";
        let cyc_b = "22222222222222222222222222222222-b";
        let cyclic = vec![
            make(&format!("/nix/store/{cyc_a}"), &[cyc_b]),
            make(&format!("/nix/store/{cyc_b}"), &[cyc_a]),
        ];
        let cyc_order = drain_all(&cyclic);
        assert_eq!(cyc_order, vec![0, 1]);
    }

    #[test]
    fn collects_multi_output_custom_out_link_symlinks() {
        let root =
            std::env::temp_dir().join(format!("garimpo-worker-outlink-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let out_path = "/nix/store/11111111111111111111111111111111-pkg-out";
        let dev_path = "/nix/store/22222222222222222222222222222222-pkg-dev";
        std::os::unix::fs::symlink(out_path, root.join("custom")).unwrap();
        std::os::unix::fs::symlink(dev_path, root.join("custom-dev")).unwrap();

        let shutdown = tokio_util::sync::CancellationToken::new();
        let found =
            crate::cache_push::collect_result_symlinks(&root, Some("custom"), &shutdown).unwrap();
        assert_eq!(found, vec![out_path, dev_path]);

        drop(std::fs::remove_dir_all(&root));
    }

    fn make_test_path_info(
        basename: &str,
        refs: &[&str],
        payload: &[u8],
    ) -> crate::cache_push::LocalPathInfo {
        use sha2::Digest as _;

        let digest: [u8; 32] = sha2::Sha256::digest(payload).into();
        crate::cache_push::LocalPathInfo {
            store_path: format!("/nix/store/{basename}"),
            nar_sha256: digest,
            nar_size: u64::try_from(payload.len()).unwrap(),
            references: refs.iter().map(|item| (*item).to_owned()).collect(),
            deriver: None,
            signatures: Vec::new(),
            ca: None,
        }
    }

    #[test]
    fn compress_nar_blocking_flushes_without_sync_and_verifies_zstd_integrity() {
        use sha2::Digest as _;

        let tmp_dir =
            std::env::temp_dir().join(format!("garimpo-worker-compress-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let payload =
            b"synthetic nar payload repeated for compression integrity check\n".repeat(64);
        let nar_sha256: [u8; 32] = sha2::Sha256::digest(&payload).into();
        let nar_size = u64::try_from(payload.len()).unwrap();
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let mid = payload.len() / 2;
        tx.try_send(crate::cache_push::CompressChunk::Data(payload[..mid].to_vec())).unwrap();
        tx.try_send(crate::cache_push::CompressChunk::Data(payload[mid..].to_vec())).unwrap();
        tx.try_send(crate::cache_push::CompressChunk::Finish).unwrap();
        drop(tx);

        let compressed = crate::cache_push::compress_nar_blocking(
            &tmp_dir,
            "/nix/store/11111111111111111111111111111111-integrity",
            nar_sha256,
            nar_size,
            rx,
        )
        .unwrap();
        let temp_path = compressed.temp_file.path().to_path_buf();
        let zst_bytes = std::fs::read(&temp_path).unwrap();
        assert_eq!(u64::try_from(zst_bytes.len()).unwrap(), compressed.file_size);
        let zst_digest: [u8; 32] = sha2::Sha256::digest(&zst_bytes).into();
        assert_eq!(zst_digest, compressed.file_sha256);
        let decoded = zstd::stream::decode_all(zst_bytes.as_slice()).unwrap();
        assert_eq!(decoded, payload);

        drop(compressed);
        assert!(!temp_path.exists());
        assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0);
        drop(std::fs::remove_dir_all(&tmp_dir));
    }

    #[tokio::test]
    async fn dag_scheduler_uploads_leaves_concurrently_and_enforces_dependency_order() {
        let leaf_a = "11111111111111111111111111111111-leaf-a";
        let leaf_b = "22222222222222222222222222222222-leaf-b";
        let leaf_c = "33333333333333333333333333333333-leaf-c";
        let leaf_d = "44444444444444444444444444444444-leaf-d";
        let mid_ab = "55555555555555555555555555555555-mid-ab";
        let mid_cd = "66666666666666666666666666666666-mid-cd";
        let root = "77777777777777777777777777777777-root";

        let closure = vec![
            make_test_path_info(root, &[mid_ab, mid_cd], b"root"),
            make_test_path_info(mid_ab, &[leaf_a, leaf_b], b"mid-ab"),
            make_test_path_info(mid_cd, &[leaf_c, leaf_d], b"mid-cd"),
            make_test_path_info(leaf_a, &[], b"leaf-a"),
            make_test_path_info(leaf_b, &[], b"leaf-b"),
            make_test_path_info(leaf_c, &[], b"leaf-c"),
            make_test_path_info(leaf_d, &[], b"leaf-d"),
        ];
        let missing_set: std::collections::BTreeSet<String> =
            closure.iter().map(|entry| entry.store_path.clone()).collect();

        let active = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let peak_active = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let completed =
            std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::<String>::new()));
        let leaf_barrier = std::sync::Arc::new(tokio::sync::Barrier::new(4));
        let shutdown = tokio_util::sync::CancellationToken::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);

        let summary = crate::cache_push::push_missing_closure(
            &closure,
            &missing_set,
            crate::cache_push::CACHE_PUSH_CONCURRENCY_MAX,
            crate::cache_push::CACHE_PUSH_BYTES_MAX,
            deadline,
            &shutdown,
            |node, info, budget, _deadline, _cancel| {
                let active = std::sync::Arc::clone(&active);
                let peak_active = std::sync::Arc::clone(&peak_active);
                let completed = std::sync::Arc::clone(&completed);
                let leaf_barrier = std::sync::Arc::clone(&leaf_barrier);
                async move {
                    let current = active.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    peak_active.fetch_max(current, std::sync::atomic::Ordering::SeqCst);

                    {
                        let done = completed.lock().unwrap();
                        for dep in &info.references {
                            let dep_path = format!("/nix/store/{dep}");
                            assert!(
                                done.contains(&dep_path),
                                "{} started before dependency {dep_path} finished",
                                info.store_path
                            );
                        }
                    }

                    if info.references.is_empty() {
                        leaf_barrier.wait().await;
                    } else {
                        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                    }

                    let crate::cache_push::ReserveOutcome::Reserved(reservation) =
                        budget.try_reserve(100)
                    else {
                        panic!("expected byte budget reservation");
                    };
                    let outcome = if node == 3 {
                        crate::cache_push::UploadOutcome::AlreadyPresent
                    } else {
                        crate::cache_push::UploadOutcome::Created
                    };
                    let bytes_received = match outcome {
                        crate::cache_push::UploadOutcome::Created => 100,
                        crate::cache_push::UploadOutcome::AlreadyPresent => 0,
                    };
                    reservation.commit(bytes_received);
                    completed.lock().unwrap().insert(info.store_path);
                    active.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    Ok(crate::cache_push::PathPushResult::Completed { outcome, bytes_received })
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(peak_active.load(std::sync::atomic::Ordering::SeqCst), 4);
        assert_eq!(summary.closure_paths, 7);
        assert_eq!(summary.missing_paths, 7);
        assert_eq!(summary.uploaded, 6);
        assert_eq!(summary.already_present, 1);
        assert_eq!(summary.bytes_uploaded, 600);
    }

    #[tokio::test]
    async fn dag_scheduler_unblocks_dependents_when_dependencies_are_already_present() {
        let leaf = "11111111111111111111111111111111-leaf";
        let present_mid = "22222222222222222222222222222222-present-mid";
        let root = "33333333333333333333333333333333-root";

        let closure = vec![
            make_test_path_info(root, &[present_mid], b"root"),
            make_test_path_info(present_mid, &[leaf], b"present-mid"),
            make_test_path_info(leaf, &[], b"leaf"),
        ];
        let mut missing_set = std::collections::BTreeSet::new();
        missing_set.insert(closure[0].store_path.clone());
        missing_set.insert(closure[2].store_path.clone());

        let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let shutdown = tokio_util::sync::CancellationToken::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);

        let summary = crate::cache_push::push_missing_closure(
            &closure,
            &missing_set,
            crate::cache_push::CACHE_PUSH_CONCURRENCY_MAX,
            crate::cache_push::CACHE_PUSH_BYTES_MAX,
            deadline,
            &shutdown,
            |_node, _info, budget, _deadline, _cancel| {
                let barrier = std::sync::Arc::clone(&barrier);
                async move {
                    barrier.wait().await;
                    let crate::cache_push::ReserveOutcome::Reserved(reservation) =
                        budget.try_reserve(50)
                    else {
                        panic!("expected byte budget reservation");
                    };
                    reservation.commit(50);
                    Ok(crate::cache_push::PathPushResult::Completed {
                        outcome: crate::cache_push::UploadOutcome::Created,
                        bytes_received: 50,
                    })
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(summary.closure_paths, 3);
        assert_eq!(summary.missing_paths, 2);
        assert_eq!(summary.uploaded, 2);
        assert_eq!(summary.bytes_uploaded, 100);
    }

    #[tokio::test]
    async fn dag_scheduler_completes_cyclic_reference_graphs_deterministically() {
        let cyc_a = "11111111111111111111111111111111-cyc-a";
        let cyc_b = "22222222222222222222222222222222-cyc-b";
        let leaf = "33333333333333333333333333333333-leaf";

        let closure = vec![
            make_test_path_info(cyc_a, &[cyc_b], b"a"),
            make_test_path_info(cyc_b, &[cyc_a], b"b"),
            make_test_path_info(leaf, &[], b"leaf"),
        ];
        let missing_set: std::collections::BTreeSet<String> =
            closure.iter().map(|entry| entry.store_path.clone()).collect();

        let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::<usize>::new()));
        let shutdown = tokio_util::sync::CancellationToken::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);

        let summary = crate::cache_push::push_missing_closure(
            &closure,
            &missing_set,
            crate::cache_push::CACHE_PUSH_CONCURRENCY_MAX,
            crate::cache_push::CACHE_PUSH_BYTES_MAX,
            deadline,
            &shutdown,
            |node, _info, budget, _deadline, _cancel| {
                let order = std::sync::Arc::clone(&order);
                async move {
                    let crate::cache_push::ReserveOutcome::Reserved(reservation) =
                        budget.try_reserve(10)
                    else {
                        panic!("expected byte budget reservation");
                    };
                    order.lock().unwrap().push(node);
                    reservation.commit(10);
                    Ok(crate::cache_push::PathPushResult::Completed {
                        outcome: crate::cache_push::UploadOutcome::Created,
                        bytes_received: 10,
                    })
                }
            },
        )
        .await
        .unwrap();

        assert_eq!(*order.lock().unwrap(), vec![2, 0, 1]);
        assert_eq!(summary.uploaded, 3);
        assert_eq!(summary.bytes_uploaded, 30);
    }

    #[tokio::test]
    async fn dag_scheduler_enforces_byte_cap_atomically_without_leaking_temp_files() {
        let tmp_dir =
            std::env::temp_dir().join(format!("garimpo-worker-cap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let closure: Vec<crate::cache_push::LocalPathInfo> = (0..6_u8)
            .map(|idx| {
                let hash = format!("{idx:032}");
                make_test_path_info(&format!("{hash}-item-{idx}"), &[], &[idx; 32])
            })
            .collect();
        let missing_set: std::collections::BTreeSet<String> =
            closure.iter().map(|entry| entry.store_path.clone()).collect();

        let max_bytes = 250_u64;
        let tmp_dir_shared: std::sync::Arc<std::path::Path> =
            std::sync::Arc::from(tmp_dir.as_path());
        let shutdown = tokio_util::sync::CancellationToken::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);

        let summary = crate::cache_push::push_missing_closure(
            &closure,
            &missing_set,
            crate::cache_push::CACHE_PUSH_CONCURRENCY_MAX,
            max_bytes,
            deadline,
            &shutdown,
            |_node, _info, budget, _deadline, _cancel| {
                let tmp_dir = std::sync::Arc::clone(&tmp_dir_shared);
                async move {
                    let (guard, _file) = crate::cache_push::TempFileGuard::create(&tmp_dir)
                        .map_err(|error| error.to_string())?;
                    let crate::cache_push::ReserveOutcome::Reserved(reservation) =
                        budget.try_reserve(100)
                    else {
                        drop(guard);
                        return Ok(crate::cache_push::PathPushResult::ByteCapReached);
                    };
                    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                    drop(guard);
                    reservation.commit(100);
                    Ok(crate::cache_push::PathPushResult::Completed {
                        outcome: crate::cache_push::UploadOutcome::Created,
                        bytes_received: 100,
                    })
                }
            },
        )
        .await
        .unwrap();

        assert!(summary.bytes_uploaded <= max_bytes);
        assert_eq!(summary.uploaded, 2);
        assert_eq!(summary.bytes_uploaded, 200);
        assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0);
        drop(std::fs::remove_dir_all(&tmp_dir));
    }

    #[tokio::test]
    async fn dag_scheduler_aborts_in_flight_dumps_on_cancellation_and_failure_with_zero_temp_files()
    {
        use std::os::unix::fs::PermissionsExt as _;

        let root =
            std::env::temp_dir().join(format!("garimpo-worker-cancel-{}", uuid::Uuid::new_v4()));
        let tmp_dir = root.join("tmp");
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let fake_nix = root.join("fake-nix.sh");
        let script = "#!/bin/sh\nsleep 30\n";
        std::fs::write(&fake_nix, script).unwrap();
        let mut perms = std::fs::metadata(&fake_nix).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&fake_nix, perms).unwrap();

        let closure: Vec<crate::cache_push::LocalPathInfo> = (0..4_u8)
            .map(|idx| {
                let hash = format!("{idx:032}");
                make_test_path_info(&format!("{hash}-slow-{idx}"), &[], b"slow-payload")
            })
            .collect();
        let missing_set: std::collections::BTreeSet<String> =
            closure.iter().map(|entry| entry.store_path.clone()).collect();

        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let env: std::sync::Arc<[(String, String)]> =
            std::sync::Arc::from(vec![("PATH".to_owned(), runtime.path)]);
        let nix_binary: std::sync::Arc<str> =
            std::sync::Arc::from(fake_nix.to_string_lossy().as_ref());
        let tmp_dir_shared: std::sync::Arc<std::path::Path> =
            std::sync::Arc::from(tmp_dir.as_path());

        let shutdown = tokio_util::sync::CancellationToken::new();
        let cancel_trigger = shutdown.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(80)).await;
            cancel_trigger.cancel();
        });
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        let cancel_result = crate::cache_push::push_missing_closure(
            &closure,
            &missing_set,
            crate::cache_push::CACHE_PUSH_CONCURRENCY_MAX,
            crate::cache_push::CACHE_PUSH_BYTES_MAX,
            deadline,
            &shutdown,
            |_node, info, _budget, task_deadline, cancel| {
                let nix_binary = std::sync::Arc::clone(&nix_binary);
                let env = std::sync::Arc::clone(&env);
                let tmp_dir = std::sync::Arc::clone(&tmp_dir_shared);
                async move {
                    let compressed = crate::cache_push::dump_and_compress(
                        &nix_binary,
                        None,
                        &env,
                        &tmp_dir,
                        &info,
                        task_deadline,
                        &cancel,
                    )
                    .await?;
                    drop(compressed);
                    Ok(crate::cache_push::PathPushResult::Completed {
                        outcome: crate::cache_push::UploadOutcome::Created,
                        bytes_received: 0,
                    })
                }
            },
        )
        .await;
        assert_eq!(cancel_result.unwrap_err(), "cancelled by worker shutdown");
        assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0);

        let shutdown_ok = tokio_util::sync::CancellationToken::new();
        let fail_result = crate::cache_push::push_missing_closure(
            &closure,
            &missing_set,
            crate::cache_push::CACHE_PUSH_CONCURRENCY_MAX,
            crate::cache_push::CACHE_PUSH_BYTES_MAX,
            deadline,
            &shutdown_ok,
            |node, info, _budget, task_deadline, cancel| {
                let nix_binary = std::sync::Arc::clone(&nix_binary);
                let env = std::sync::Arc::clone(&env);
                let tmp_dir = std::sync::Arc::clone(&tmp_dir_shared);
                async move {
                    if node == 0 {
                        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                        return Err("simulated fatal upload failure".to_owned());
                    }
                    let compressed = crate::cache_push::dump_and_compress(
                        &nix_binary,
                        None,
                        &env,
                        &tmp_dir,
                        &info,
                        task_deadline,
                        &cancel,
                    )
                    .await?;
                    drop(compressed);
                    Ok(crate::cache_push::PathPushResult::Completed {
                        outcome: crate::cache_push::UploadOutcome::Created,
                        bytes_received: 0,
                    })
                }
            },
        )
        .await;
        assert_eq!(fail_result.unwrap_err(), "simulated fatal upload failure");
        assert!(!shutdown_ok.is_cancelled());
        assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0);

        let shutdown_timeout = tokio_util::sync::CancellationToken::new();
        let short_deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(80);
        let timeout_result = crate::cache_push::push_missing_closure(
            &closure,
            &missing_set,
            crate::cache_push::CACHE_PUSH_CONCURRENCY_MAX,
            crate::cache_push::CACHE_PUSH_BYTES_MAX,
            short_deadline,
            &shutdown_timeout,
            |_node, info, _budget, task_deadline, cancel| {
                let nix_binary = std::sync::Arc::clone(&nix_binary);
                let env = std::sync::Arc::clone(&env);
                let tmp_dir = std::sync::Arc::clone(&tmp_dir_shared);
                async move {
                    let compressed = crate::cache_push::dump_and_compress(
                        &nix_binary,
                        None,
                        &env,
                        &tmp_dir,
                        &info,
                        task_deadline,
                        &cancel,
                    )
                    .await?;
                    drop(compressed);
                    Ok(crate::cache_push::PathPushResult::Completed {
                        outcome: crate::cache_push::UploadOutcome::Created,
                        bytes_received: 0,
                    })
                }
            },
        )
        .await;
        assert_eq!(timeout_result.unwrap_err(), "cache push deadline exceeded");
        assert!(!shutdown_timeout.is_cancelled());
        assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0);

        drop(std::fs::remove_dir_all(&root));
    }

    #[tokio::test(start_paused = true)]
    async fn concurrent_dag_scheduler_outperforms_serial_baseline_with_verification_delay() {
        const VERIFICATION_DELAY: std::time::Duration = std::time::Duration::from_millis(30);
        const LEAF_ROUNDS: u32 = 3;
        const MID_ROUNDS: u32 = 1;
        const ROOT_ROUNDS: u32 = 1;

        let tmp_dir =
            std::env::temp_dir().join(format!("garimpo-worker-bench-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let payload = b"benchmark nix store path payload data for zstd compression\n".repeat(128);
        let mut closure = Vec::new();
        let mut leaf_names = Vec::new();
        for idx in 0..12_u8 {
            let name = format!("{idx:032}-leaf-{idx}");
            closure.push(make_test_path_info(&name, &[], &payload));
            leaf_names.push(name);
        }
        let mut mid_names = Vec::new();
        for group in 0..3_usize {
            let name = format!("1{group:031}-mid-{group}");
            let refs: Vec<&str> =
                leaf_names[group * 4..(group + 1) * 4].iter().map(String::as_str).collect();
            closure.push(make_test_path_info(&name, &refs, &payload));
            mid_names.push(name);
        }
        let root_refs: Vec<&str> = mid_names.iter().map(String::as_str).collect();
        closure.push(make_test_path_info(
            "20000000000000000000000000000000-root",
            &root_refs,
            &payload,
        ));
        let missing_set: std::collections::BTreeSet<String> =
            closure.iter().map(|entry| entry.store_path.clone()).collect();

        let run_bench = |concurrency: usize| {
            let closure = closure.clone();
            let missing_set = missing_set.clone();
            let payload = payload.clone();
            let tmp_dir_shared: std::sync::Arc<std::path::Path> =
                std::sync::Arc::from(tmp_dir.as_path());
            async move {
                let shutdown = tokio_util::sync::CancellationToken::new();
                let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
                let started = tokio::time::Instant::now();
                let summary = crate::cache_push::push_missing_closure(
                    &closure,
                    &missing_set,
                    concurrency,
                    crate::cache_push::CACHE_PUSH_BYTES_MAX,
                    deadline,
                    &shutdown,
                    |_node, info, budget, _deadline, _cancel| {
                        let payload = payload.clone();
                        let tmp_dir = std::sync::Arc::clone(&tmp_dir_shared);
                        async move {
                            let compressed = tokio::task::spawn_blocking(move || {
                                let (tx, rx) = tokio::sync::mpsc::channel(4);
                                tx.try_send(crate::cache_push::CompressChunk::Data(payload))
                                    .unwrap();
                                tx.try_send(crate::cache_push::CompressChunk::Finish).unwrap();
                                drop(tx);
                                crate::cache_push::compress_nar_blocking(
                                    &tmp_dir,
                                    &info.store_path,
                                    info.nar_sha256,
                                    info.nar_size,
                                    rx,
                                )
                            })
                            .await
                            .unwrap()?;
                            let file_size = compressed.file_size;
                            let crate::cache_push::ReserveOutcome::Reserved(reservation) =
                                budget.try_reserve(file_size)
                            else {
                                panic!("expected byte budget reservation");
                            };
                            tokio::time::sleep(VERIFICATION_DELAY).await;
                            drop(compressed);
                            reservation.commit(file_size);
                            Ok(crate::cache_push::PathPushResult::Completed {
                                outcome: crate::cache_push::UploadOutcome::Created,
                                bytes_received: file_size,
                            })
                        }
                    },
                )
                .await
                .unwrap();
                (summary, started.elapsed())
            }
        };

        let (serial_summary, serial_elapsed) = run_bench(1).await;
        let (concurrent_summary, concurrent_elapsed) =
            run_bench(crate::cache_push::CACHE_PUSH_CONCURRENCY_MAX).await;

        assert_eq!(serial_summary, concurrent_summary);
        assert_eq!(concurrent_summary.uploaded, 16);
        assert_eq!(serial_elapsed, VERIFICATION_DELAY * 16);
        assert_eq!(
            concurrent_elapsed,
            VERIFICATION_DELAY * (LEAF_ROUNDS + MID_ROUNDS + ROOT_ROUNDS)
        );
        assert_eq!(std::fs::read_dir(&tmp_dir).unwrap().count(), 0);
        drop(std::fs::remove_dir_all(&tmp_dir));
    }

    #[test]
    fn byte_budget_releases_dropped_reservations_and_reports_cap_hit_once() {
        let budget = std::sync::Arc::new(crate::cache_push::ByteBudget::new(200));

        let crate::cache_push::ReserveOutcome::Reserved(first) = budget.try_reserve(120) else {
            panic!("expected first reservation");
        };
        assert_eq!(budget.in_flight_bytes(), 120);
        drop(first);
        assert_eq!(budget.in_flight_bytes(), 0);

        let crate::cache_push::ReserveOutcome::Reserved(second) = budget.try_reserve(150) else {
            panic!("expected second reservation after drop released bytes");
        };
        assert_eq!(budget.in_flight_bytes(), 150);

        match budget.try_reserve(100) {
            crate::cache_push::ReserveOutcome::CapReached { accounted_bytes } => {
                assert_eq!(accounted_bytes, 150);
            },
            _ => panic!("expected first cap hit"),
        }
        assert!(budget.is_cap_reached());
        assert!(matches!(budget.try_reserve(1), crate::cache_push::ReserveOutcome::AlreadyCapped));

        second.commit(150);
        assert_eq!(budget.in_flight_bytes(), 0);
    }

    #[test]
    fn validate_bytes_received_rejects_server_overcount() {
        let info = make_test_path_info("11111111111111111111111111111111-item", &[], b"payload");
        assert_eq!(crate::cache_push::validate_bytes_received(&info, 0, 128), Ok(0));
        assert_eq!(crate::cache_push::validate_bytes_received(&info, 128, 128), Ok(128));
        assert!(crate::cache_push::validate_bytes_received(&info, 129, 128).is_err());
    }

    #[tokio::test]
    async fn target_max_concurrency_keeps_machine_uploads_serial() {
        let channel = tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy();
        let token = crate::agent::Token::parse("test-worker-token").unwrap();
        let job_client = crate::proto::worker_service_client::WorkerServiceClient::with_interceptor(
            channel.clone(),
            crate::agent::bearer(&token),
        );
        let machine_client = crate::cache_push::MachineClient::new(channel);
        let key = crate::cache_push::SigningKey::parse(
            "cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY=",
        )
        .unwrap();

        let job = crate::cache_push::Target::Job {
            client: &job_client,
            cache: "main",
            job_id: 1,
            lease_id: 1,
        };
        let machine = crate::cache_push::Target::Machine {
            client: &machine_client,
            cache: "main",
            machine: "desktop",
            key: &key,
        };

        assert_eq!(job.max_concurrency(), crate::cache_push::CACHE_PUSH_CONCURRENCY_MAX);
        assert_eq!(machine.max_concurrency(), 1);
    }

    #[test]
    fn discover_output_paths_runs_filesystem_scans_on_blocking_pool() {
        use std::os::unix::fs::PermissionsExt as _;

        struct TempDir(std::path::PathBuf);
        impl Drop for TempDir {
            fn drop(&mut self) {
                drop(std::fs::remove_dir_all(&self.0));
            }
        }

        let temp = TempDir(
            std::env::temp_dir().join(format!("garimpo-worker-nonblock-{}", uuid::Uuid::new_v4())),
        );
        let root = &temp.0;
        std::fs::create_dir_all(root).unwrap();

        let count = 16_usize;
        let mut expected_paths = Vec::with_capacity(count);
        for idx in 0..count {
            let store_path = format!("/nix/store/{idx:032}-out");
            std::os::unix::fs::symlink(&store_path, root.join(format!("result-{idx:04}"))).unwrap();
            expected_paths.push(store_path);
        }
        expected_paths.sort();
        expected_paths.dedup();

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();

        let occupy_blocking_pool = || {
            let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
            let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
            let blocker = tokio::task::spawn_blocking(move || {
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap();
            });
            started_rx.recv().unwrap();
            (release_tx, blocker)
        };

        runtime.block_on(async {
            let shutdown = tokio_util::sync::CancellationToken::new();
            let command = vec!["custom-build".to_owned()];

            let (release_scan, blocker_scan) = occupy_blocking_pool();
            let mut scan = std::pin::pin!(crate::cache_push::discover_output_paths(
                root,
                &command,
                &[],
                crate::NixSystem::X86_64Linux,
                crate::cache_push::OUTPUT_DISCOVERY_TIMEOUT,
                &shutdown,
            ));
            let scan_blocked =
                tokio::time::timeout(std::time::Duration::from_millis(100), &mut scan).await;
            assert!(scan_blocked.is_err(), "symlink scan ran on the runtime's own thread");
            release_scan.send(()).unwrap();
            blocker_scan.await.unwrap();
            let outputs = scan.await.unwrap();
            assert_eq!(outputs.roots, expected_paths);
            assert_eq!(outputs.absent, Vec::<String>::new());

            let (release_flake, blocker_flake) = occupy_blocking_pool();
            let missing_flake_cmd =
                vec!["/nonexistent/nix".to_owned(), "flake".to_owned(), "check".to_owned()];
            let mut missing_flake = std::pin::pin!(crate::cache_push::discover_output_paths(
                root,
                &missing_flake_cmd,
                &[],
                crate::NixSystem::X86_64Linux,
                crate::cache_push::OUTPUT_DISCOVERY_TIMEOUT,
                &shutdown,
            ));
            let flake_blocked =
                tokio::time::timeout(std::time::Duration::from_millis(100), &mut missing_flake)
                    .await;
            assert!(flake_blocked.is_err(), "flake.nix metadata check ran on executor thread");
            release_flake.send(()).unwrap();
            blocker_flake.await.unwrap();
            let missing_flake = missing_flake.await.unwrap();
            assert_eq!(missing_flake.roots, Vec::<String>::new());
            assert_eq!(missing_flake.absent, Vec::<String>::new());

            let mut eval_paths = expected_paths.clone();
            eval_paths.push(expected_paths[0].clone());
            let json_payload = serde_json::to_string_pretty(&eval_paths).unwrap();
            let json_file = root.join("eval-output.json");
            std::fs::write(&json_file, format!("{json_payload}\n")).unwrap();
            let done_marker = root.join("fake-nix-done");
            let fake_nix = root.join("nix");
            std::fs::write(
                &fake_nix,
                format!(
                    "#!/bin/sh\n\
                     while IFS= read -r line || [ -n \"$line\" ]; do\n\
                       printf '%s\\n' \"$line\"\n\
                     done < \"{}\"\n\
                     : > \"{}\"\n",
                    json_file.display(),
                    done_marker.display(),
                ),
            )
            .unwrap();
            std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

            let flake_cmd = vec![
                fake_nix.to_string_lossy().into_owned(),
                "flake".to_owned(),
                "check".to_owned(),
                "path:/unused".to_owned(),
            ];
            let (release_meta, blocker_meta) = occupy_blocking_pool();
            let mut flake_discover = std::pin::pin!(crate::cache_push::discover_output_paths(
                root,
                &flake_cmd,
                &[],
                crate::NixSystem::X86_64Linux,
                crate::cache_push::OUTPUT_DISCOVERY_TIMEOUT,
                &shutdown,
            ));
            let wait_for_fake_nix = async {
                for _ in 0..100 {
                    if done_marker.exists() {
                        return true;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                false
            };
            let saw_fake_nix = tokio::select! {
                res = &mut flake_discover => {
                    panic!("metadata scan finished while blocking pool was occupied: {res:?}");
                },
                seen = wait_for_fake_nix => seen,
            };
            assert!(saw_fake_nix, "fake nix script did not exit while blocking pool was occupied");
            let meta_blocked =
                tokio::time::timeout(std::time::Duration::from_millis(100), &mut flake_discover)
                    .await;
            assert!(meta_blocked.is_err(), "local-store metadata scan ran on executor thread");
            release_meta.send(()).unwrap();
            blocker_meta.await.unwrap();
            let flake_outputs = flake_discover.await.unwrap();
            assert_eq!(flake_outputs.roots, Vec::<String>::new());
            assert_eq!(flake_outputs.absent, expected_paths);

            let (release_cancel, blocker_cancel) = occupy_blocking_pool();
            let cancel_token = tokio_util::sync::CancellationToken::new();
            let mut cancelling = std::pin::pin!(crate::cache_push::discover_output_paths(
                root,
                &command,
                &[],
                crate::NixSystem::X86_64Linux,
                crate::cache_push::OUTPUT_DISCOVERY_TIMEOUT,
                &cancel_token,
            ));
            let still_pending =
                tokio::time::timeout(std::time::Duration::from_millis(50), &mut cancelling).await;
            assert!(still_pending.is_err());
            cancel_token.cancel();
            let cancelled_err = cancelling.await.unwrap_err();
            assert_eq!(cancelled_err, "cancelled by worker shutdown");
            release_cancel.send(()).unwrap();
            blocker_cancel.await.unwrap();

            let cancelled = tokio_util::sync::CancellationToken::new();
            cancelled.cancel();
            let pre_cancelled_err = crate::cache_push::discover_output_paths(
                root,
                &command,
                &[],
                crate::NixSystem::X86_64Linux,
                crate::cache_push::OUTPUT_DISCOVERY_TIMEOUT,
                &cancelled,
            )
            .await
            .unwrap_err();
            assert_eq!(pre_cancelled_err, "cancelled by worker shutdown");

            let (release_timeout, blocker_timeout) = occupy_blocking_pool();
            let timed_out_err = crate::cache_push::discover_output_paths(
                root,
                &command,
                &[],
                crate::NixSystem::X86_64Linux,
                std::time::Duration::from_millis(50),
                &shutdown,
            )
            .await
            .unwrap_err();
            assert_eq!(timed_out_err, "scanning result symlinks timed out");
            release_timeout.send(()).unwrap();
            blocker_timeout.await.unwrap();
        });
    }

    #[test]
    fn build_nix_args_preserves_exact_flag_and_positional_order() {
        let eval_args = super::build_nix_args(
            "nix-command flakes",
            &["eval", "--json", "--no-write-lock-file"],
            true,
            Some("local?root=/tmp/store"),
            &["--apply", "x: x"],
            &[".#checks.x86_64-linux"],
        );
        assert_eq!(
            eval_args,
            vec![
                "--extra-experimental-features",
                "nix-command flakes",
                "eval",
                "--json",
                "--no-write-lock-file",
                "--impure",
                "--store",
                "local?root=/tmp/store",
                "--apply",
                "x: x",
                "--",
                ".#checks.x86_64-linux",
            ]
        );

        let installables = vec![".#a".to_owned(), ".#b".to_owned()];
        let build_args = super::build_nix_args(
            "nix-command flakes",
            &["path-info", "--json", "--no-write-lock-file"],
            false,
            None,
            &[],
            &installables,
        );
        assert_eq!(
            build_args,
            vec![
                "--extra-experimental-features",
                "nix-command flakes",
                "path-info",
                "--json",
                "--no-write-lock-file",
                "--",
                ".#a",
                ".#b",
            ]
        );

        let batch = vec!["/nix/store/11111111111111111111111111111111-a".to_owned()];
        let closure_args = super::build_nix_args(
            "nix-command",
            &["path-info", "--recursive", "--json"],
            false,
            Some("daemon"),
            &[],
            &batch,
        );
        assert_eq!(
            closure_args,
            vec![
                "--extra-experimental-features",
                "nix-command",
                "path-info",
                "--recursive",
                "--json",
                "--store",
                "daemon",
                "--",
                "/nix/store/11111111111111111111111111111111-a",
            ]
        );

        let dump_args = super::build_nix_args(
            "nix-command",
            &["store", "dump-path"],
            false,
            None,
            &[],
            &["/nix/store/22222222222222222222222222222222-b"],
        );
        assert_eq!(
            dump_args,
            vec![
                "--extra-experimental-features",
                "nix-command",
                "store",
                "dump-path",
                "--",
                "/nix/store/22222222222222222222222222222222-b",
            ]
        );
    }

    #[tokio::test]
    async fn select_until_shutdown_or_deadline_handles_completion_shutdown_and_timeout() {
        let store_path = "/nix/store/11111111111111111111111111111111-demo";
        let shutdown = tokio_util::sync::CancellationToken::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        let completed = super::select_until_shutdown_or_deadline(
            &shutdown,
            deadline,
            store_path,
            "nix store dump-path",
            async { 42_u32 },
        )
        .await;
        assert_eq!(completed, Ok(42));

        let cancelled = tokio_util::sync::CancellationToken::new();
        cancelled.cancel();
        let cancelled_err = super::select_until_shutdown_or_deadline(
            &cancelled,
            deadline,
            store_path,
            "compressing NAR",
            async { 42_u32 },
        )
        .await;
        assert_eq!(cancelled_err, Err(super::CANCELLED_ERROR.to_owned()));

        let expired = tokio::time::Instant::now();
        let timeout_err = super::select_until_shutdown_or_deadline(
            &shutdown,
            expired,
            store_path,
            "finalizing compressed NAR",
            std::future::pending::<()>(),
        )
        .await;
        assert_eq!(timeout_err, Err(format!("{store_path}: finalizing compressed NAR timed out")));
    }
}
