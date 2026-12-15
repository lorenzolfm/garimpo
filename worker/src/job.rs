use std::os::unix::process::ExitStatusExt as _;
use tracing::Instrument as _;

const COMPLETE_ATTEMPTS: u32 = 5;
const COMPLETE_RPC_STEPS_MAX: u32 = COMPLETE_ATTEMPTS + 1;
const COMPLETE_BACKOFF: std::time::Duration = std::time::Duration::from_secs(2);
const LOGS_WAIT: std::time::Duration = std::time::Duration::from_secs(60);
const RENEWS_PER_TTL: u32 = 3;
const MIRROR_REF_PREFIX: &str = "refs/garimpo/commits";
const MIRROR_COMMIT_REFS_MAX: usize = 64;
const MIRROR_PRUNE_BATCH_MAX: usize = 256;
const MIRROR_REF_LIST_BYTES_MAX: usize = 512 * 1024;
const FLAKE_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const FLAKE_PROBE_OUTPUT_MAX_BYTES: usize = 16 * 1024;
const FLAKE_PROBE_CHUNK_BYTES: usize = 4 * 1024;
const FLAKE_PROBE_DRAIN_CHUNKS_MAX: usize = 1024;
const FLAKE_CHECKS_PROBE_EXPR: &str = "x: builtins.isAttrs x && builtins.attrNames x != []";
const FLAKE_REPORT_ATTEMPTS: u32 = 3;
const FLAKE_REPORT_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1);

const _: () = assert!(COMPLETE_ATTEMPTS > 0);
const _: () = assert!(COMPLETE_RPC_STEPS_MAX == COMPLETE_ATTEMPTS + 1);
const _: () = assert!(MIRROR_COMMIT_REFS_MAX > 0);
const _: () = assert!(MIRROR_PRUNE_BATCH_MAX > 0);
const _: () = assert!(MIRROR_REF_LIST_BYTES_MAX > 0);
const _: () = assert!(FLAKE_PROBE_TIMEOUT.as_secs() > 0);
const _: () = assert!(FLAKE_PROBE_OUTPUT_MAX_BYTES > 0);
const _: () = assert!(FLAKE_PROBE_CHUNK_BYTES > 0);
const _: () = assert!(FLAKE_PROBE_DRAIN_CHUNKS_MAX > 0);
const _: () = assert!(FLAKE_REPORT_ATTEMPTS > 0);

#[derive(Debug, Clone, PartialEq)]
pub enum Ending {
    Complete(crate::proto::complete_job_request::Outcome),
    Abandon(crate::process::StopCause),
}

#[must_use]
pub fn elapsed_text(elapsed: std::time::Duration) -> String {
    let secs = elapsed.as_secs();
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else if minutes > 0 {
        format!("{minutes}m {seconds:02}s")
    } else {
        format!("{}.{}s", seconds, elapsed.subsec_millis() / 100)
    }
}

fn failed(exit_code: Option<i32>, summary: String) -> Ending {
    Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
        crate::proto::JobFailedInput { exit_code, summary_markdown: Some(summary) },
    ))
}

#[must_use]
pub fn exited(status: std::process::ExitStatus, command: &str, elapsed: &str) -> Ending {
    match (status.code(), status.signal()) {
        (Some(0), _) => Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
            crate::proto::JobSucceededInput {
                summary_markdown: Some(format!("`{command}` passed in {elapsed}.")),
            },
        )),
        (Some(code), _) => {
            failed(Some(code), format!("`{command}` exited with code {code} after {elapsed}."))
        },
        (None, Some(signal)) => {
            failed(None, format!("`{command}` was killed by signal {signal} after {elapsed}."))
        },
        (None, None) => failed(None, format!("`{command}` ended with {status} after {elapsed}.")),
    }
}

fn stopped(cause: crate::process::StopCause, timeout: std::time::Duration) -> Ending {
    match cause {
        crate::process::StopCause::TimedOut => Ending::Complete(
            crate::proto::complete_job_request::Outcome::TimedOut(crate::proto::JobTimedOutInput {
                summary_markdown: Some(format!(
                    "Killed at garimpo-worker's job timeout of {}.",
                    elapsed_text(timeout)
                )),
            }),
        ),
        crate::process::StopCause::Cancelled
        | crate::process::StopCause::LeaseLost
        | crate::process::StopCause::Shutdown => Ending::Abandon(cause),
    }
}

#[must_use]
pub fn is_commit(sha: &str) -> bool {
    sha.len() == 40 && sha.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[must_use]
pub fn clone_url(base: &str, owner: &str, repo: &str) -> String {
    format!("{base}/{owner}/{repo}.git")
}

async fn keep_lease(
    mut client: crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    ttl: std::time::Duration,
) -> crate::process::StopCause {
    let every = ttl / RENEWS_PER_TTL;
    let mut valid_until = tokio::time::Instant::now() + ttl;
    loop {
        let asked = tokio::time::Instant::now();
        let mut request = tonic::Request::new(crate::proto::RenewLeaseRequest {
            job_id,
            lease_id,
            lease_ttl: Some(prost_types::Duration {
                seconds: i64::try_from(ttl.as_secs()).unwrap_or(i64::MAX),
                nanos: 0,
            }),
            mark_running: true,
        });
        request.set_timeout(every.min(crate::agent::RPC_TIMEOUT));
        match client.renew_lease(request).await {
            Ok(response) if response.get_ref().cancel_requested => {
                tracing::info!("the run was cancelled");
                return crate::process::StopCause::Cancelled;
            },
            Ok(_) => valid_until = asked + ttl,
            Err(status) if status.code() == tonic::Code::FailedPrecondition => {
                tracing::warn!(%status, "garimpo no longer holds this lease");
                return crate::process::StopCause::LeaseLost;
            },
            Err(status) => {
                tracing::warn!(%status, "renewing the lease failed");
                if tokio::time::Instant::now() >= valid_until {
                    return crate::process::StopCause::LeaseLost;
                }
            },
        }
        tokio::time::sleep(every).await;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Credential {
    LeaseCloneToken,
    GithubTokenFile,
}

impl Credential {
    const fn describe(self) -> &'static str {
        match self {
            Self::LeaseCloneToken => "the lease's GitHub App clone token",
            Self::GithubTokenFile => "--github-token-file",
        }
    }
}

struct CloneAuth {
    credential: Credential,
    git: crate::secrets::GitCloneAuth,
}

fn clone_auth(
    git_base_url: &str,
    clone_token: Option<crate::secrets::SecretValue>,
    github_token: Option<&str>,
) -> Result<Option<CloneAuth>, &'static str> {
    if !git_base_url.starts_with("https://") && !git_base_url.starts_with("http://") {
        return Ok(None);
    }
    let (credential, token) = match (clone_token, github_token) {
        (Some(token), _) => (Credential::LeaseCloneToken, token),
        (None, Some(token)) => {
            (Credential::GithubTokenFile, crate::secrets::SecretValue::new(token))
        },
        (None, None) => return Ok(None),
    };
    let git = crate::secrets::GitCloneAuth::for_github_token(git_base_url, token)?;
    Ok(Some(CloneAuth { credential, git }))
}

struct MirrorCheckout {
    dir: std::path::PathBuf,
    lock: std::sync::Arc<tokio::sync::Mutex<()>>,
}

struct Checkout<'a> {
    url: String,
    sha: &'a str,
    parent: &'a std::path::Path,
    dir: &'a std::path::Path,
    mirror: MirrorCheckout,
    env: &'a [(String, String)],
    auth: Option<&'a crate::secrets::GitCloneAuth>,
}

fn mirror_key(url: &str) -> artifacts::layout::Sha256Hex {
    assert!(!url.is_empty(), "mirror URL must not be empty");
    artifacts::layout::Sha256Hex::digest(url.as_bytes())
}

fn is_valid_mirror_commit_ref(ref_name: &str) -> bool {
    ref_name
        .strip_prefix(MIRROR_REF_PREFIX)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(is_commit)
}

fn job_env(state_dir: &std::path::Path, scratch: &std::path::Path) -> Vec<(String, String)> {
    let mut runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
    let cache = state_dir.join(crate::agent::CACHE_DIR);
    runtime.xdg_cache_home = Some(cache.to_string_lossy().into_owned());
    let scrubbed = crate::secrets::ScrubbedEnv::build(
        &runtime,
        &scratch.join("home"),
        &scratch.join("tmp"),
        &std::collections::BTreeMap::new(),
        &[],
        true,
    );
    scrubbed.vars().iter().map(|(key, value)| (key.clone(), value.clone())).collect()
}

fn git_env(
    job_env: &[(String, String)],
    auth: Option<&crate::secrets::GitCloneAuth>,
) -> zeroize::Zeroizing<Vec<(String, String)>> {
    let mut env = zeroize::Zeroizing::new(Vec::with_capacity(job_env.len() + 4));
    env.extend_from_slice(job_env);
    match auth {
        Some(auth) => {
            env.extend(auth.git_env().map(|(key, value)| (key.to_owned(), value.to_owned())));
        },
        None => env.push(("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned())),
    }
    env
}

fn git_step_label(argv: &[String]) -> String {
    assert!(!argv.is_empty(), "git step argv must not be empty");
    if argv.first().map(String::as_str) == Some("git") {
        let mut index = 1;
        while index < argv.len() {
            match argv[index].as_str() {
                "-c" | "--git-dir" => index = index.saturating_add(2),
                subcommand => return format!("git {subcommand}"),
            }
        }
    }
    argv[..2.min(argv.len())].join(" ")
}

async fn run_git_step(
    argv: &[String],
    cwd: &std::path::Path,
    env: &[(String, String)],
    masker: &std::sync::Arc<crate::secrets::SecretMasker>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
    job_timeout: std::time::Duration,
) -> Option<Ending> {
    assert!(!argv.is_empty(), "git step argv must not be empty");
    let step = crate::process::Step {
        argv,
        cwd,
        env,
        stdout: crate::upload::Stream::System,
        stderr: crate::upload::Stream::System,
        masker,
    };
    let text = git_step_label(argv);
    match crate::process::run(&step, logs, stopper).await {
        crate::process::StepEnd::Exited(status) if status.success() => None,
        crate::process::StepEnd::Exited(status) => {
            Some(failed(None, format!("`{text}` failed ({status}), see the log.")))
        },
        crate::process::StepEnd::SpawnFailed(error) => {
            Some(failed(None, format!("Could not start `git`: {error}.")))
        },
        crate::process::StepEnd::WaitFailed(error) => {
            Some(failed(None, format!("Lost track of `{text}`: {error}.")))
        },
        crate::process::StepEnd::Stopped(cause) => Some(stopped(cause, job_timeout)),
    }
}

async fn kill_and_reap_child(child: &mut tokio::process::Child, label: &str) {
    if let Err(error) = child.kill().await
        && error.kind() != std::io::ErrorKind::InvalidInput
    {
        tracing::warn!(%error, label, "failed to kill mirror helper process");
    }
    if let Err(error) = child.wait().await {
        tracing::warn!(%error, label, "failed to reap mirror helper process");
    }
}

async fn mirror_has_commit(
    mirror_dir: &std::path::Path,
    sha: &str,
    env: &[(String, String)],
    stopper: &mut crate::process::Stopper,
) -> Result<bool, crate::process::StopCause> {
    assert!(mirror_dir.is_absolute(), "mirror dir must be an absolute path");
    assert!(is_commit(sha), "mirror commit check requires a full 40-char commit SHA");
    let mut command = tokio::process::Command::new("git");
    command
        .arg("--git-dir")
        .arg(mirror_dir)
        .args(["cat-file", "-e", &format!("{sha}^{{commit}}")])
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "failed to start git cat-file on mirror; falling back to fetch");
            return Ok(false);
        },
    };
    tokio::select! {
        waited = child.wait() => match waited {
            Ok(status) => Ok(status.success()),
            Err(error) => {
                tracing::warn!(%error, "failed to wait for git cat-file on mirror");
                Ok(false)
            },
        },
        cause = stopper.wait() => {
            kill_and_reap_child(&mut child, "git cat-file").await;
            Err(cause)
        },
    }
}

async fn prune_mirror_refs(
    mirror_dir: &std::path::Path,
    keep_ref: &str,
    env: &[(String, String)],
    stopper: &mut crate::process::Stopper,
) -> Result<(), crate::process::StopCause> {
    use tokio::io::AsyncReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    assert!(mirror_dir.is_absolute(), "mirror dir must be an absolute path");
    assert!(is_valid_mirror_commit_ref(keep_ref), "keep_ref must be a mirror commit ref");

    let mut list = tokio::process::Command::new("git");
    list.arg("--git-dir")
        .arg(mirror_dir)
        .args(["for-each-ref", "--format=%(refname)", "--sort=-committerdate", MIRROR_REF_PREFIX])
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut list_child = match list.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "failed to spawn git for-each-ref for mirror pruning");
            return Ok(());
        },
    };
    let Some(stdout_pipe) = list_child.stdout.take() else {
        kill_and_reap_child(&mut list_child, "git for-each-ref").await;
        return Ok(());
    };
    let read_limit = u64::try_from(MIRROR_REF_LIST_BYTES_MAX).unwrap_or(u64::MAX);
    let mut raw_stdout = Vec::new();
    let list_result = tokio::select! {
        res = async {
            stdout_pipe.take(read_limit).read_to_end(&mut raw_stdout).await?;
            list_child.wait().await
        } => res,
        cause = stopper.wait() => {
            kill_and_reap_child(&mut list_child, "git for-each-ref").await;
            return Err(cause);
        },
    };
    match list_result {
        Ok(status) if status.success() => {},
        Ok(status) => {
            tracing::warn!(%status, "git for-each-ref failed while pruning mirror refs");
            return Ok(());
        },
        Err(error) => {
            tracing::warn!(%error, "reading git for-each-ref failed while pruning mirror refs");
            return Ok(());
        },
    }
    let stdout = String::from_utf8_lossy(&raw_stdout);
    let stale: Vec<&str> = stdout
        .lines()
        .filter(|line| is_valid_mirror_commit_ref(line) && *line != keep_ref)
        .skip(MIRROR_COMMIT_REFS_MAX.saturating_sub(1))
        .take(MIRROR_PRUNE_BATCH_MAX)
        .collect();
    assert!(stale.len() <= MIRROR_PRUNE_BATCH_MAX);
    if stale.is_empty() {
        return Ok(());
    }

    let mut update = tokio::process::Command::new("git");
    update
        .args(["-c", "gc.autoDetach=false"])
        .arg("--git-dir")
        .arg(mirror_dir)
        .args(["update-ref", "--stdin"])
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut update_child = match update.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "failed to spawn git update-ref for mirror pruning");
            return Ok(());
        },
    };
    let mut batch = String::new();
    for ref_name in stale {
        batch.push_str("delete ");
        batch.push_str(ref_name);
        batch.push('\n');
    }
    let mut stdin_pipe = update_child.stdin.take();
    let update_result = tokio::select! {
        res = async {
            if let Some(mut stdin) = stdin_pipe.take() {
                stdin.write_all(batch.as_bytes()).await?;
                stdin.shutdown().await?;
            }
            update_child.wait().await
        } => res,
        cause = stopper.wait() => {
            drop(stdin_pipe);
            kill_and_reap_child(&mut update_child, "git update-ref").await;
            return Err(cause);
        },
    };
    match update_result {
        Ok(status) if status.success() => {},
        Ok(status) => {
            tracing::warn!(%status, "git update-ref failed while pruning mirror refs");
        },
        Err(error) => {
            tracing::warn!(%error, "writing to git update-ref failed while pruning mirror refs");
        },
    }
    Ok(())
}

async fn check_out(
    checkout: &Checkout<'_>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
    job_timeout: std::time::Duration,
) -> Option<Ending> {
    assert!(is_commit(checkout.sha), "check_out requires a full 40-char commit SHA");
    assert!(!checkout.url.starts_with('-'), "checkout URL must not start with '-'");
    assert!(checkout.mirror.dir.is_absolute(), "mirror dir must be an absolute path");

    let masker = match checkout.auth {
        Some(auth) => crate::secrets::SecretMasker::from_secrets(auth.mask_secrets().iter()),
        None => Ok(crate::secrets::SecretMasker::empty()),
    };
    let masker = match masker {
        Ok(masker) => std::sync::Arc::new(masker),
        Err(error) => {
            return Some(failed(None, format!("Could not mask the clone token: {error}.")));
        },
    };
    let auth_env = git_env(checkout.env, checkout.auth);
    let local_env = git_env(checkout.env, None);
    let dir = checkout.dir.to_string_lossy().into_owned();
    let mirror_dir = &checkout.mirror.dir;
    let mirror_str = mirror_dir.to_string_lossy().into_owned();

    let guard = tokio::select! {
        guard = checkout.mirror.lock.lock() => guard,
        cause = stopper.wait() => return Some(stopped(cause, job_timeout)),
    };
    if !mirror_dir.join("HEAD").exists() {
        let init_mirror = vec![
            "git".to_owned(),
            "init".to_owned(),
            "--bare".to_owned(),
            "--quiet".to_owned(),
            mirror_str.clone(),
        ];
        if let Some(ending) = run_git_step(
            &init_mirror,
            checkout.parent,
            &local_env,
            &masker,
            logs,
            stopper,
            job_timeout,
        )
        .await
        {
            drop(guard);
            return Some(ending);
        }
    }
    let commit_ref = format!("{MIRROR_REF_PREFIX}/{}", checkout.sha);
    let has_commit = match mirror_has_commit(mirror_dir, checkout.sha, &local_env, stopper).await {
        Ok(has_commit) => has_commit,
        Err(cause) => {
            drop(guard);
            return Some(stopped(cause, job_timeout));
        },
    };
    if has_commit {
        let pin_ref = vec![
            "git".to_owned(),
            "-c".to_owned(),
            "gc.autoDetach=false".to_owned(),
            "--git-dir".to_owned(),
            mirror_str.clone(),
            "update-ref".to_owned(),
            commit_ref.clone(),
            checkout.sha.to_owned(),
        ];
        if let Some(ending) =
            run_git_step(&pin_ref, checkout.parent, &local_env, &masker, logs, stopper, job_timeout)
                .await
        {
            drop(guard);
            return Some(ending);
        }
    } else {
        let refspec = format!("+{}:{commit_ref}", checkout.sha);
        let fetch_mirror = vec![
            "git".to_owned(),
            "-c".to_owned(),
            "gc.autoDetach=false".to_owned(),
            "--git-dir".to_owned(),
            mirror_str.clone(),
            "fetch".to_owned(),
            "--no-tags".to_owned(),
            "--quiet".to_owned(),
            checkout.url.clone(),
            refspec,
        ];
        if let Some(ending) = run_git_step(
            &fetch_mirror,
            checkout.parent,
            &auth_env,
            &masker,
            logs,
            stopper,
            job_timeout,
        )
        .await
        {
            drop(guard);
            return Some(ending);
        }
    }
    if let Err(cause) = prune_mirror_refs(mirror_dir, &commit_ref, &local_env, stopper).await {
        drop(guard);
        return Some(stopped(cause, job_timeout));
    }

    let init_worktree = vec!["git".to_owned(), "init".to_owned(), "--quiet".to_owned(), dir];
    if let Some(ending) = run_git_step(
        &init_worktree,
        checkout.parent,
        &local_env,
        &masker,
        logs,
        stopper,
        job_timeout,
    )
    .await
    {
        drop(guard);
        return Some(ending);
    }
    let fetch_local = vec![
        "git".to_owned(),
        "fetch".to_owned(),
        "--no-tags".to_owned(),
        "--quiet".to_owned(),
        mirror_str,
        commit_ref,
    ];
    let local_fetch_ending =
        run_git_step(&fetch_local, checkout.dir, &local_env, &masker, logs, stopper, job_timeout)
            .await;
    drop(guard);
    if let Some(ending) = local_fetch_ending {
        return Some(ending);
    }

    let detach = vec![
        "git".to_owned(),
        "checkout".to_owned(),
        "--quiet".to_owned(),
        "--detach".to_owned(),
        checkout.sha.to_owned(),
    ];
    run_git_step(&detach, checkout.dir, &local_env, &masker, logs, stopper, job_timeout).await
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum ExecutionTimings {
    #[default]
    BeforeCheckout,
    AfterCheckout {
        checkout: std::time::Duration,
    },
    AfterBuild {
        checkout: std::time::Duration,
        build: std::time::Duration,
    },
}

impl ExecutionTimings {
    const fn checkout(self) -> Option<std::time::Duration> {
        match self {
            Self::BeforeCheckout => None,
            Self::AfterCheckout { checkout } | Self::AfterBuild { checkout, .. } => Some(checkout),
        }
    }

    const fn build(self) -> Option<std::time::Duration> {
        match self {
            Self::BeforeCheckout | Self::AfterCheckout { .. } => None,
            Self::AfterBuild { build, .. } => Some(build),
        }
    }
}

fn classify_flake_checks_probe(success: bool, stdout: &[u8], stderr: &[u8]) -> Option<bool> {
    if success {
        return match std::str::from_utf8(stdout).ok().map(str::trim) {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        };
    }
    let stderr_text = String::from_utf8_lossy(stderr);
    if stderr_text.contains("does not provide attribute") { Some(false) } else { None }
}

async fn read_bounded_tail<R: tokio::io::AsyncRead + Unpin>(
    stream: Option<R>,
    max_bytes: usize,
) -> Vec<u8> {
    use tokio::io::AsyncReadExt as _;

    assert!(max_bytes > 0);
    let Some(mut reader) = stream else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(max_bytes.saturating_add(FLAKE_PROBE_CHUNK_BYTES));
    let mut chunk = [0_u8; FLAKE_PROBE_CHUNK_BYTES];
    for _ in 0..FLAKE_PROBE_DRAIN_CHUNKS_MAX {
        match reader.read(&mut chunk).await {
            Ok(0) => break,
            Ok(read) => {
                out.extend_from_slice(&chunk[..read]);
                if out.len() > max_bytes {
                    let excess = out.len() - max_bytes;
                    out.drain(..excess);
                }
                assert!(out.len() <= max_bytes);
            },
            Err(error) => {
                tracing::debug!(%error, "reading flake probe output failed");
                break;
            },
        }
    }
    assert!(out.len() <= max_bytes);
    out
}

async fn probe_root_flake_x86_64_linux_checks_with_binary(
    source: &std::path::Path,
    env: &[(String, String)],
    shutdown: &tokio_util::sync::CancellationToken,
    nix_binary: &str,
) -> Option<bool> {
    match tokio::fs::try_exists(source.join(crate::config::FLAKE_FILE_NAME)).await {
        Ok(true) => {},
        Ok(false) => return Some(false),
        Err(error) => {
            tracing::debug!(%error, "checking flake.nix existence failed");
            return None;
        },
    }
    let mut command = tokio::process::Command::new(nix_binary);
    command
        .args([
            "eval",
            "--extra-experimental-features",
            "nix-command flakes",
            "--json",
            "--no-write-lock-file",
            ".#checks.x86_64-linux",
            "--apply",
            FLAKE_CHECKS_PROBE_EXPR,
        ])
        .current_dir(source)
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::debug!(%error, binary = nix_binary, "could not spawn nix for flake probe");
            return None;
        },
    };
    let group =
        child.id().and_then(|id| i32::try_from(id).ok()).and_then(rustix::process::Pid::from_raw);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let result = {
        let run_probe = async {
            let (stdout_bytes, stderr_bytes, status) = tokio::join!(
                read_bounded_tail(stdout, FLAKE_PROBE_OUTPUT_MAX_BYTES),
                read_bounded_tail(stderr, FLAKE_PROBE_OUTPUT_MAX_BYTES),
                child.wait(),
            );
            match status {
                Ok(exit) => {
                    classify_flake_checks_probe(exit.success(), &stdout_bytes, &stderr_bytes)
                },
                Err(error) => {
                    tracing::debug!(%error, "waiting for root flake probe process failed");
                    None
                },
            }
        };
        tokio::select! {
            biased;
            () = shutdown.cancelled() => {
                tracing::debug!("root flake checks.x86_64-linux probe stopped on shutdown");
                None
            },
            () = tokio::time::sleep(FLAKE_PROBE_TIMEOUT) => {
                tracing::debug!("root flake checks.x86_64-linux probe timed out");
                None
            },
            result = run_probe => result,
        }
    };
    if let Some(group) = group {
        crate::process::signal_group(group, rustix::process::Signal::KILL);
    }
    drop(child.wait().await);
    result
}

struct BackgroundFlakeProbe {
    run_id: i64,
    source: std::path::PathBuf,
    env: Vec<(String, String)>,
    guard: crate::agent::FlakeProbeGuard,
}

enum FlakeProbePlan {
    Skip,
    Cached(bool),
    Background(BackgroundFlakeProbe),
}

async fn execute(
    context: &crate::agent::Context,
    assignment: &crate::proto::LeasedJobAssignment,
    clone_token: Option<crate::secrets::SecretValue>,
    job: &crate::proto::Job,
    scratch: &std::path::Path,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> (Ending, ExecutionTimings, FlakeProbePlan) {
    let (Some(run), Some(project)) = (assignment.run.as_ref(), assignment.project.as_ref()) else {
        return (
            failed(
                None,
                "garimpo leased this job without its run or project; is it older than this \
                 garimpo-worker?"
                    .to_owned(),
            ),
            ExecutionTimings::BeforeCheckout,
            FlakeProbePlan::Skip,
        );
    };
    logs.system(&format!(
        "garimpo-worker {} on {}: job {} `{}` of run {}, {} {} at {}",
        crate::VERSION,
        context.options.name,
        job.id,
        job.name,
        run.id,
        project.slug,
        run.ref_name,
        run.head_sha
    ))
    .await;
    if !assignment.secrets.is_empty() {
        logs.system(&format!(
            "{} project secrets were resolved for this job; garimpo-worker does not hand \
             secrets to jobs yet",
            assignment.secrets.len()
        ))
        .await;
    }
    if job.kind != i32::from(crate::proto::JobKind::Step) {
        return (
            failed(
                None,
                "garimpo-worker runs `step` jobs only; nix_eval and nix_build jobs come later."
                    .to_owned(),
            ),
            ExecutionTimings::BeforeCheckout,
            FlakeProbePlan::Skip,
        );
    }
    if !is_commit(&run.head_sha) {
        return (
            failed(None, format!("`{}` is not a full commit SHA.", run.head_sha)),
            ExecutionTimings::BeforeCheckout,
            FlakeProbePlan::Skip,
        );
    }
    for dir in [scratch.to_path_buf(), scratch.join("home"), scratch.join("tmp")] {
        if let Err(error) = std::fs::create_dir(&dir) {
            return (
                failed(None, format!("Could not create {}: {error}.", dir.display())),
                ExecutionTimings::BeforeCheckout,
                FlakeProbePlan::Skip,
            );
        }
    }
    let auth = match clone_auth(
        &context.options.git_base_url,
        clone_token,
        context.github_token.as_ref().map(crate::agent::Token::as_str),
    ) {
        Ok(auth) => auth,
        Err(reason) => {
            return (
                failed(None, format!("Could not set up git's clone credential: {reason}.")),
                ExecutionTimings::BeforeCheckout,
                FlakeProbePlan::Skip,
            );
        },
    };
    let env = job_env(&context.options.state_dir, scratch);
    let source = scratch.join("src");
    let url = clone_url(&context.options.git_base_url, &project.github_owner, &project.github_repo);
    let key = mirror_key(&url);
    let mirror = MirrorCheckout {
        dir: context.git_cache_dir.join(format!("{}.git", key.as_str())),
        lock: context.git_mirrors.for_key(&key),
    };
    let checkout = Checkout {
        url,
        sha: &run.head_sha,
        parent: &context.jobs_dir,
        dir: &source,
        mirror,
        env: &env,
        auth: auth.as_ref().map(|auth| &auth.git),
    };
    let with = auth.as_ref().map_or("no credential", |auth| auth.credential.describe());
    logs.system(&format!("fetching {} at {} with {with}", checkout.url, checkout.sha)).await;
    let checkout_started = tokio::time::Instant::now();
    let fetched = check_out(&checkout, logs, stopper, context.options.job_timeout).await;
    let checkout_elapsed = checkout_started.elapsed();
    drop(checkout);
    drop(auth);
    if let Some(ending) = fetched {
        return (
            ending,
            ExecutionTimings::AfterCheckout { checkout: checkout_elapsed },
            FlakeProbePlan::Skip,
        );
    }
    let command = context.options.command.join(" ");
    logs.system(&format!("running `{command}`")).await;
    let started = tokio::time::Instant::now();
    let step = crate::process::Step {
        argv: &context.options.command,
        cwd: &source,
        env: &env,
        stdout: crate::upload::Stream::Stdout,
        stderr: crate::upload::Stream::Stderr,
        masker: &std::sync::Arc::new(crate::secrets::SecretMasker::empty()),
    };
    let end = crate::process::run(&step, logs, stopper).await;
    let build_elapsed = started.elapsed();
    let timings = if matches!(end, crate::process::StepEnd::SpawnFailed(_)) {
        ExecutionTimings::AfterCheckout { checkout: checkout_elapsed }
    } else {
        ExecutionTimings::AfterBuild { checkout: checkout_elapsed, build: build_elapsed }
    };
    let elapsed = elapsed_text(build_elapsed);
    let ending = match end {
        crate::process::StepEnd::Exited(status) => exited(status, &command, &elapsed),
        crate::process::StepEnd::SpawnFailed(error) => {
            failed(None, format!("Could not start `{command}`: {error}."))
        },
        crate::process::StepEnd::WaitFailed(error) => {
            failed(None, format!("Lost track of `{command}`: {error}."))
        },
        crate::process::StepEnd::Stopped(cause) => stopped(cause, context.options.job_timeout),
    };
    let flake_plan = if matches!(
        ending,
        Ending::Complete(
            crate::proto::complete_job_request::Outcome::Succeeded(_)
                | crate::proto::complete_job_request::Outcome::Failed(_)
        )
    ) {
        if run.root_flake_has_x86_64_linux_checks.is_some() {
            FlakeProbePlan::Skip
        } else {
            let flake_key =
                crate::agent::FlakeChecksKey { mirror_key: key, head_sha: run.head_sha.clone() };
            match context.flake_checks.try_begin_probe(&flake_key) {
                crate::agent::FlakeProbeClaim::Cached(value) => FlakeProbePlan::Cached(value),
                crate::agent::FlakeProbeClaim::AlreadyInFlight => FlakeProbePlan::Skip,
                crate::agent::FlakeProbeClaim::StartProbe(guard) => {
                    FlakeProbePlan::Background(BackgroundFlakeProbe {
                        run_id: run.id,
                        source,
                        env,
                        guard,
                    })
                },
            }
        }
    } else {
        FlakeProbePlan::Skip
    };
    (ending, timings, flake_plan)
}

fn ending_line(ending: &Ending) -> String {
    match ending {
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(input)) => {
            format!("succeeded: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(input)) => {
            format!("failed: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Cancelled(input)) => {
            format!("cancelled: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(input)) => {
            format!("timed out: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Abandon(cause) => format!("stopped ({cause:?}); not reporting an outcome"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompleteRetryAction {
    RetryWithoutStats,
    RetryAfterBackoff(std::time::Duration),
    Stop,
}

fn complete_retry_action(
    status: &tonic::Status,
    has_stats: bool,
    attempt: u32,
) -> CompleteRetryAction {
    assert!(attempt >= 1, "attempt counter must be 1-based");
    assert!(attempt <= COMPLETE_ATTEMPTS, "attempt counter must stay within COMPLETE_ATTEMPTS");
    match status.code() {
        tonic::Code::InvalidArgument if has_stats => CompleteRetryAction::RetryWithoutStats,
        tonic::Code::FailedPrecondition | tonic::Code::InvalidArgument => CompleteRetryAction::Stop,
        _ if attempt < COMPLETE_ATTEMPTS => {
            CompleteRetryAction::RetryAfterBackoff(COMPLETE_BACKOFF * attempt)
        },
        _ => CompleteRetryAction::Stop,
    }
}

type CompleteResult = Result<crate::proto::CompleteJobResponse, tonic::Status>;
type FlakeReportResult = Result<crate::proto::ReportRunFlakeChecksResponse, tonic::Status>;

trait JobBackend: Clone + Send + Sync + 'static {
    fn start_logs(
        &self,
        job_id: i64,
        lease_id: i64,
    ) -> (crate::upload::Sender, tokio::task::JoinHandle<crate::upload::Uploaded>);

    fn start_lease_keeper(
        &self,
        job_id: i64,
        lease_id: i64,
        ttl: std::time::Duration,
    ) -> tokio::task::JoinHandle<crate::process::StopCause>;

    fn send_complete_job(
        &self,
        request: crate::proto::CompleteJobRequest,
    ) -> impl std::future::Future<Output = CompleteResult> + Send;

    fn send_report_run_flake_checks(
        &self,
        request: crate::proto::ReportRunFlakeChecksRequest,
    ) -> impl std::future::Future<Output = FlakeReportResult> + Send;
}

impl JobBackend for crate::agent::Client {
    fn start_logs(
        &self,
        job_id: i64,
        lease_id: i64,
    ) -> (crate::upload::Sender, tokio::task::JoinHandle<crate::upload::Uploaded>) {
        crate::upload::start(self.clone(), job_id, lease_id)
    }

    fn start_lease_keeper(
        &self,
        job_id: i64,
        lease_id: i64,
        ttl: std::time::Duration,
    ) -> tokio::task::JoinHandle<crate::process::StopCause> {
        tokio::spawn(
            keep_lease(self.clone(), job_id, lease_id, ttl).instrument(tracing::Span::current()),
        )
    }

    async fn send_complete_job(
        &self,
        request: crate::proto::CompleteJobRequest,
    ) -> Result<crate::proto::CompleteJobResponse, tonic::Status> {
        let mut request = tonic::Request::new(request);
        request.set_timeout(crate::agent::RPC_TIMEOUT);
        self.clone().complete_job(request).await.map(tonic::Response::into_inner)
    }

    async fn send_report_run_flake_checks(
        &self,
        request: crate::proto::ReportRunFlakeChecksRequest,
    ) -> Result<crate::proto::ReportRunFlakeChecksResponse, tonic::Status> {
        let mut request = tonic::Request::new(request);
        request.set_timeout(crate::agent::RPC_TIMEOUT);
        self.clone().report_run_flake_checks(request).await.map(tonic::Response::into_inner)
    }
}

async fn complete<B: JobBackend>(
    backend: &B,
    job_id: i64,
    lease_id: i64,
    outcome: crate::proto::complete_job_request::Outcome,
    execution_stats: Option<crate::proto::JobExecutionStats>,
) {
    let mut message = crate::proto::CompleteJobRequest {
        job_id,
        lease_id,
        outcome: Some(outcome),
        stats: execution_stats,
    };
    let mut attempt: u32 = 1;
    let mut stripped_stats = false;
    for _ in 0..COMPLETE_RPC_STEPS_MAX {
        assert!(attempt <= COMPLETE_ATTEMPTS);
        match backend.send_complete_job(message.clone()).await {
            Ok(response) => {
                tracing::info!(
                    job_state = response.job.map(|job| job.state),
                    run_state = response.run.map(|run| run.state),
                    "reported the job's outcome"
                );
                return;
            },
            Err(status) => match complete_retry_action(&status, message.stats.is_some(), attempt) {
                CompleteRetryAction::RetryWithoutStats => {
                    assert!(!stripped_stats, "stats can only be stripped once");
                    tracing::warn!(
                        %status,
                        "garimpo rejected job execution stats; retrying completion without stats"
                    );
                    message.stats = None;
                    stripped_stats = true;
                },
                CompleteRetryAction::RetryAfterBackoff(delay) => {
                    tracing::warn!(attempt, %status, "reporting the job's outcome failed");
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                },
                CompleteRetryAction::Stop => {
                    if status.code() == tonic::Code::FailedPrecondition {
                        tracing::warn!(%status, "garimpo refused the outcome: the lease is gone");
                    } else if status.code() == tonic::Code::InvalidArgument {
                        tracing::error!(%status, "garimpo rejected the job's outcome as invalid");
                    } else {
                        tracing::warn!(attempt, %status, "reporting the job's outcome failed");
                        tracing::error!(
                            "gave up reporting the job's outcome; its lease will expire into \
                             worker_lost"
                        );
                    }
                    return;
                },
            },
        }
    }
    unreachable!("complete loop terminates within COMPLETE_RPC_STEPS_MAX iterations");
}

async fn report_flake_checks<B: JobBackend>(
    backend: &B,
    shutdown: &tokio_util::sync::CancellationToken,
    run_id: i64,
    root_flake_has_x86_64_linux_checks: bool,
) {
    let request =
        crate::proto::ReportRunFlakeChecksRequest { run_id, root_flake_has_x86_64_linux_checks };
    for attempt in 1..=FLAKE_REPORT_ATTEMPTS {
        if shutdown.is_cancelled() {
            return;
        }
        match backend.send_report_run_flake_checks(request).await {
            Ok(response) => {
                tracing::debug!(
                    run_id,
                    root_flake_has_x86_64_linux_checks,
                    updated = response.updated,
                    "reported async run flake checks probe result"
                );
                return;
            },
            Err(status)
                if matches!(
                    status.code(),
                    tonic::Code::InvalidArgument
                        | tonic::Code::FailedPrecondition
                        | tonic::Code::Unauthenticated
                ) =>
            {
                tracing::warn!(run_id, %status, "garimpo rejected async run flake checks report");
                return;
            },
            Err(status) if attempt < FLAKE_REPORT_ATTEMPTS => {
                tracing::warn!(
                    run_id,
                    attempt,
                    %status,
                    "reporting async run flake checks failed; retrying"
                );
                tokio::select! {
                    () = shutdown.cancelled() => return,
                    () = tokio::time::sleep(FLAKE_REPORT_BACKOFF * attempt) => {},
                }
            },
            Err(status) => {
                tracing::warn!(
                    run_id,
                    attempt,
                    %status,
                    "gave up reporting async run flake checks"
                );
                return;
            },
        }
    }
}

async fn remove_scratch(scratch: std::path::PathBuf) {
    match tokio::task::spawn_blocking(move || crate::agent::remove_tree(&scratch)).await {
        Ok(Ok(_)) => {},
        Ok(Err(error)) => {
            tracing::warn!(%error, "could not remove the scratch dir");
        },
        Err(error) => {
            tracing::warn!(%error, "the scratch dir cleanup task failed");
        },
    }
}

async fn run_with_backend<B: JobBackend>(
    context: &std::sync::Arc<crate::agent::Context>,
    mut assignment: crate::proto::LeasedJobAssignment,
    backend: B,
) {
    let clone_token = assignment.clone_token.take().map(crate::secrets::SecretValue::new);
    let lease_id = assignment.lease_id;
    let Some(job) = assignment.job.clone() else {
        tracing::error!(lease_id, "garimpo leased a job without the job; leaving it to expire");
        return;
    };
    let project = assignment.project.as_ref().map(|project| project.slug.as_str());
    let span = tracing::info_span!("job", job_id = job.id, lease_id, run_id = job.run_id, project,);
    async {
        tracing::info!(name = job.name, "leased a job");
        let scratch = context.jobs_dir.join(format!("job-{}-lease-{lease_id}", job.id));
        let (logs, uploaded) = backend.start_logs(job.id, lease_id);
        let keeper = backend.start_lease_keeper(job.id, lease_id, context.options.lease_ttl);
        let mut stopper = crate::process::Stopper::new(
            context.shutdown.clone(),
            tokio::time::Instant::now() + context.options.job_timeout,
            keeper,
        );
        let (ending, timings, flake_plan) =
            execute(context, &assignment, clone_token, &job, &scratch, &logs, &mut stopper).await;
        drop(assignment);
        let line = ending_line(&ending);
        tracing::info!(ending = line, "the job ended");
        logs.system(&line).await;
        drop(logs);
        let (upload_duration, log_bytes_lost) =
            match tokio::time::timeout(LOGS_WAIT, uploaded).await {
                Ok(Ok(summary)) => {
                    if summary.dropped_bytes > 0 {
                        tracing::warn!(?summary, "some of the job's log did not reach garimpo");
                    }
                    (summary.duration, Some(summary.dropped_bytes))
                },
                Ok(Err(error)) => {
                    tracing::error!(%error, "the log upload task failed");
                    (None, None)
                },
                Err(_) => {
                    tracing::error!("the log upload did not finish in time");
                    (None, None)
                },
            };
        let cached_flake_checks = match &flake_plan {
            FlakeProbePlan::Cached(value) => Some(*value),
            FlakeProbePlan::Skip | FlakeProbePlan::Background(_) => None,
        };
        if let Ending::Complete(outcome) = ending {
            let stats = crate::proto::JobExecutionStats {
                nix_builds: None,
                eval_cache_status: None,
                checkout_duration: timings.checkout().map(crate::proto_duration),
                eval_duration: None,
                build_duration: timings.build().map(crate::proto_duration),
                upload_duration: upload_duration.map(crate::proto_duration),
                log_bytes_lost,
                root_flake_has_x86_64_linux_checks: cached_flake_checks,
            };
            let has_any_stat = stats.checkout_duration.is_some()
                || stats.build_duration.is_some()
                || stats.upload_duration.is_some()
                || stats.log_bytes_lost.is_some()
                || stats.root_flake_has_x86_64_linux_checks.is_some();
            complete(&backend, job.id, lease_id, outcome, has_any_stat.then_some(stats)).await;
        }
        drop(stopper);
        match flake_plan {
            FlakeProbePlan::Background(probe) if !context.shutdown.is_cancelled() => {
                let probe_context = std::sync::Arc::clone(context);
                context.flake_probes.spawn(async move {
                    let permit = tokio::select! {
                        biased;
                        () = probe_context.shutdown.cancelled() => None,
                        acquired = std::sync::Arc::clone(&probe_context.flake_probe_permits)
                            .acquire_owned() => acquired.ok(),
                    };
                    if let Some(permit) = permit {
                        let observed = probe_root_flake_x86_64_linux_checks_with_binary(
                            &probe.source,
                            &probe.env,
                            &probe_context.shutdown,
                            &probe_context.nix_binary,
                        )
                        .await;
                        drop(permit);
                        probe.guard.finish(observed);
                        if let Some(has_checks) = observed
                            && !probe_context.shutdown.is_cancelled()
                        {
                            report_flake_checks(
                                &backend,
                                &probe_context.shutdown,
                                probe.run_id,
                                has_checks,
                            )
                            .await;
                        }
                    } else {
                        drop(probe.guard);
                    }
                    remove_scratch(scratch).await;
                });
            },
            FlakeProbePlan::Background(probe) => {
                drop(probe.guard);
                remove_scratch(scratch).await;
            },
            FlakeProbePlan::Skip | FlakeProbePlan::Cached(_) => {
                remove_scratch(scratch).await;
            },
        }
    }
    .instrument(span)
    .await;
}

pub async fn run(
    context: &std::sync::Arc<crate::agent::Context>,
    assignment: crate::proto::LeasedJobAssignment,
) {
    run_with_backend(context, assignment, context.client.clone()).await;
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt as _;

    fn summary(ending: &crate::job::Ending) -> (&'static str, Option<i32>, String) {
        match ending {
            crate::job::Ending::Complete(
                crate::proto::complete_job_request::Outcome::Succeeded(input),
            ) => ("succeeded", None, input.summary_markdown.clone().unwrap()),
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
                input,
            )) => ("failed", input.exit_code, input.summary_markdown.clone().unwrap()),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn maps_exit_statuses_to_outcomes() {
        let ok =
            crate::job::exited(std::process::ExitStatus::from_raw(0), "nix flake check -L", "3.0s");
        assert_eq!(
            summary(&ok),
            ("succeeded", None, "`nix flake check -L` passed in 3.0s.".to_owned())
        );
        let code =
            crate::job::exited(std::process::ExitStatus::from_raw(1 << 8), "false", "1m 02s");
        assert_eq!(
            summary(&code),
            ("failed", Some(1), "`false` exited with code 1 after 1m 02s.".to_owned())
        );
        let killed = crate::job::exited(std::process::ExitStatus::from_raw(9), "sleep 9", "0.5s");
        assert_eq!(
            summary(&killed),
            ("failed", None, "`sleep 9` was killed by signal 9 after 0.5s.".to_owned())
        );
    }

    #[test]
    fn abandons_on_cancel_lease_loss_and_shutdown_but_reports_a_timeout() {
        let timeout = std::time::Duration::from_mins(90);
        for cause in [
            crate::process::StopCause::Cancelled,
            crate::process::StopCause::LeaseLost,
            crate::process::StopCause::Shutdown,
        ] {
            assert_eq!(crate::job::stopped(cause, timeout), crate::job::Ending::Abandon(cause));
        }
        assert_eq!(
            crate::job::stopped(crate::process::StopCause::TimedOut, timeout),
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(
                crate::proto::JobTimedOutInput {
                    summary_markdown: Some(
                        "Killed at garimpo-worker's job timeout of 1h 30m 00s.".to_owned()
                    ),
                }
            ))
        );
    }

    #[test]
    fn classifies_flake_checks_probe_output() {
        assert_eq!(crate::job::classify_flake_checks_probe(true, b"true\n", b""), Some(true));
        assert_eq!(crate::job::classify_flake_checks_probe(true, b"false\n", b""), Some(false));
        assert_eq!(crate::job::classify_flake_checks_probe(true, b"unexpected", b""), None);
        assert_eq!(
            crate::job::classify_flake_checks_probe(
                false,
                b"",
                b"error: flake 'path:/tmp/x' does not provide attribute 'checks.x86_64-linux'\n",
            ),
            Some(false)
        );
        assert_eq!(
            crate::job::classify_flake_checks_probe(false, b"", b"error: syntax error"),
            None
        );
    }

    #[tokio::test]
    async fn flake_checks_probe_detects_missing_flake_and_drains_large_stderr() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir =
            std::env::temp_dir().join(format!("garimpo-flake-probe-test-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&dir));
        std::fs::create_dir_all(&dir).unwrap();
        let shutdown = tokio_util::sync::CancellationToken::new();

        let no_flake = crate::job::probe_root_flake_x86_64_linux_checks_with_binary(
            &dir,
            &[],
            &shutdown,
            "/nonexistent/nix",
        )
        .await;
        assert_eq!(no_flake, Some(false));

        std::fs::write(dir.join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        let missing_bin = crate::job::probe_root_flake_x86_64_linux_checks_with_binary(
            &dir,
            &[],
            &shutdown,
            "/nonexistent/nix",
        )
        .await;
        assert_eq!(missing_bin, None);

        let env = [("PATH".to_owned(), crate::secrets::WorkerRuntimeEnv::from_host_minimal().path)];
        let noisy_ok = dir.join("fake-nix-ok.sh");
        std::fs::write(
            &noisy_ok,
            concat!(
                "#!/bin/sh\n",
                "awk 'BEGIN { for (i = 0; i < 600; i++) ",
                "print \"warning: verbose nix eval line \" i }' >&2\n",
                "printf 'true\\n'\n",
            ),
        )
        .unwrap();
        std::fs::set_permissions(&noisy_ok, std::fs::Permissions::from_mode(0o755)).unwrap();
        let noisy_ok_result = crate::job::probe_root_flake_x86_64_linux_checks_with_binary(
            &dir,
            &env,
            &shutdown,
            noisy_ok.to_str().unwrap(),
        )
        .await;
        assert_eq!(noisy_ok_result, Some(true));

        let noisy_missing = dir.join("fake-nix-missing.sh");
        std::fs::write(
            &noisy_missing,
            concat!(
                "#!/bin/sh\n",
                "awk 'BEGIN { for (i = 0; i < 600; i++) ",
                "print \"warning: verbose nix eval line \" i }' >&2\n",
                "echo \"error: flake does not provide attribute 'checks.x86_64-linux'\" >&2\n",
                "exit 1\n",
            ),
        )
        .unwrap();
        std::fs::set_permissions(&noisy_missing, std::fs::Permissions::from_mode(0o755)).unwrap();
        let noisy_missing_result = crate::job::probe_root_flake_x86_64_linux_checks_with_binary(
            &dir,
            &env,
            &shutdown,
            noisy_missing.to_str().unwrap(),
        )
        .await;
        assert_eq!(noisy_missing_result, Some(false));

        drop(std::fs::remove_dir_all(&dir));
    }

    #[test]
    fn formats_elapsed_times() {
        assert_eq!(crate::job::elapsed_text(std::time::Duration::from_millis(1_250)), "1.2s");
        assert_eq!(crate::job::elapsed_text(std::time::Duration::from_secs(65)), "1m 05s");
        assert_eq!(crate::job::elapsed_text(std::time::Duration::from_secs(3_725)), "1h 02m 05s");
    }

    #[test]
    fn takes_only_full_lowercase_commits_and_builds_the_clone_url() {
        assert!(crate::job::is_commit(&"a".repeat(40)));
        assert!(!crate::job::is_commit(&"A".repeat(40)));
        assert!(!crate::job::is_commit("-uploadpack=evil"));
        assert!(!crate::job::is_commit(&"a".repeat(39)));
        assert_eq!(
            crate::job::clone_url("https://github.com", "lorenzolfm", "garimpo"),
            "https://github.com/lorenzolfm/garimpo.git"
        );
    }
    const CLONE_TOKEN: &str = "ghs_LeaseCloneToken0123456789abcdefABCDEF";
    const FILE_TOKEN: &str = "ghp_FileTokenTheServerDoesNotAccept012345";

    fn git(cwd: &std::path::Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(["-c", "user.name=garimpo", "-c", "user.email=garimpo@example.invalid"])
            .args(args)
            .current_dir(cwd)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", cwd)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    struct Request {
        method: String,
        path: String,
        query: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    fn read_request(stream: &std::net::TcpStream) -> Request {
        use std::io::BufRead as _;
        use std::io::Read as _;
        let mut reader = std::io::BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap().to_owned();
        let target = parts.next().unwrap();
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let (path, query) = (path.to_owned(), query.to_owned());
        let mut headers = Vec::new();
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            let header = line.trim_end();
            if header.is_empty() {
                break;
            }
            let (name, value) = header.split_once(':').unwrap();
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
        let length = headers
            .iter()
            .find(|(name, _)| name == "content-length")
            .map_or(0, |(_, value)| value.parse().unwrap());
        assert!(!headers.iter().any(|(name, _)| name == "transfer-encoding"));
        let mut body = vec![0_u8; length];
        reader.read_exact(&mut body).unwrap();
        Request { method, path, query, headers, body }
    }

    fn serve_git(root: &std::path::Path, request: &Request) -> Vec<u8> {
        use std::io::Write as _;
        let mut command = std::process::Command::new("git");
        command
            .arg("http-backend")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_PROJECT_ROOT", root)
            .env("GIT_HTTP_EXPORT_ALL", "1")
            .env("REQUEST_METHOD", &request.method)
            .env("PATH_INFO", &request.path)
            .env("QUERY_STRING", &request.query)
            .env("CONTENT_LENGTH", request.body.len().to_string())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped());
        for (name, value) in &request.headers {
            match name.as_str() {
                "content-type" => command.env("CONTENT_TYPE", value),
                other => {
                    command.env(format!("HTTP_{}", other.replace('-', "_").to_uppercase()), value)
                },
            };
        }
        let mut child = command.spawn().unwrap();
        child.stdin.take().unwrap().write_all(&request.body).unwrap();
        let output = child.wait_with_output().unwrap();
        let split = output.stdout.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
        let head = String::from_utf8(output.stdout[..split].to_vec()).unwrap();
        let mut status = "200 OK".to_owned();
        let mut response = Vec::new();
        for header in head.split("\r\n") {
            match header.strip_prefix("Status: ") {
                Some(value) => value.clone_into(&mut status),
                None => response.extend_from_slice(format!("{header}\r\n").as_bytes()),
            }
        }
        let mut whole = format!("HTTP/1.1 {status}\r\n").into_bytes();
        whole.append(&mut response);
        whole.extend_from_slice(b"Connection: close\r\n\r\n");
        whole.extend_from_slice(&output.stdout[split + 4..]);
        whole
    }

    struct ServerTrace {
        requests: std::sync::atomic::AtomicUsize,
        upload_pack_bodies: std::sync::Mutex<Vec<Vec<u8>>>,
    }

    impl ServerTrace {
        fn new() -> std::sync::Arc<Self> {
            std::sync::Arc::new(Self {
                requests: std::sync::atomic::AtomicUsize::new(0),
                upload_pack_bodies: std::sync::Mutex::new(Vec::new()),
            })
        }

        fn request_count(&self) -> usize {
            self.requests.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn upload_pack_bodies(&self) -> Vec<Vec<u8>> {
            self.upload_pack_bodies.lock().unwrap().clone()
        }
    }

    fn private_git_server(root: std::path::PathBuf) -> (String, std::sync::Arc<ServerTrace>) {
        use base64::Engine as _;
        use std::io::Write as _;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let expected = format!(
            "basic {}",
            base64::engine::general_purpose::STANDARD
                .encode(format!("x-access-token:{CLONE_TOKEN}"))
        );
        let trace = ServerTrace::new();
        let trace_clone = std::sync::Arc::clone(&trace);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let request = read_request(&stream);
                trace_clone.requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if request.path.ends_with("/git-upload-pack") {
                    trace_clone.upload_pack_bodies.lock().unwrap().push(request.body.clone());
                }
                let authorization = request
                    .headers
                    .iter()
                    .find(|(name, _)| name == "authorization")
                    .map(|(_, value)| value.clone());
                let response =
                    if authorization.is_some_and(|value| value.eq_ignore_ascii_case(&expected)) {
                        serve_git(&root, &request)
                    } else {
                        b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"git\"\r\n\
                      Content-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec()
                    };
                stream.write_all(&response).unwrap();
            }
        });
        (base, trace)
    }

    async fn logged(
        run: impl AsyncFnOnce(
            &crate::upload::Sender,
            &mut crate::process::Stopper,
        ) -> Option<crate::job::Ending>,
    ) -> (Option<crate::job::Ending>, String) {
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            tokio::time::Instant::now() + std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let ending = run(&logs, &mut stopper).await;
        drop(logs);
        let mut log = Vec::new();
        while let Some((_, bytes)) = receiver.recv().await {
            log.extend_from_slice(&bytes);
        }
        (ending, String::from_utf8(log).unwrap())
    }

    async fn check_out_with_mirror(
        scratch: &std::path::Path,
        mirror_dir: std::path::PathBuf,
        mirror_lock: std::sync::Arc<tokio::sync::Mutex<()>>,
        base: &str,
        sha: &str,
        auth: Option<&crate::secrets::GitCloneAuth>,
    ) -> (Option<crate::job::Ending>, String) {
        let dir = scratch.join("src");
        let env = crate::job::job_env(scratch, scratch);
        let checkout = crate::job::Checkout {
            url: crate::job::clone_url(base, "lorenzolfm", "private"),
            sha,
            parent: scratch,
            dir: &dir,
            mirror: crate::job::MirrorCheckout { dir: mirror_dir, lock: mirror_lock },
            env: &env,
            auth,
        };
        let timeout = std::time::Duration::from_mins(1);
        logged(async |logs, stopper| crate::job::check_out(&checkout, logs, stopper, timeout).await)
            .await
    }

    async fn check_out_into(
        scratch: &std::path::Path,
        base: &str,
        sha: &str,
        auth: Option<&crate::secrets::GitCloneAuth>,
    ) -> (Option<crate::job::Ending>, String) {
        check_out_with_mirror(
            scratch,
            scratch.join("mirror.git"),
            std::sync::Arc::new(tokio::sync::Mutex::new(())),
            base,
            sha,
            auth,
        )
        .await
    }

    async fn job_step(scratch: &std::path::Path, argv: &[&str]) -> String {
        let argv: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
        let env = crate::job::job_env(scratch, scratch);
        let masker = std::sync::Arc::new(crate::secrets::SecretMasker::empty());
        let step = crate::process::Step {
            argv: &argv,
            cwd: &scratch.join("src"),
            env: &env,
            stdout: crate::upload::Stream::Stdout,
            stderr: crate::upload::Stream::Stderr,
            masker: &masker,
        };
        let (ending, log) = logged(async |logs, stopper| {
            let end = crate::process::run(&step, logs, stopper).await;
            assert!(matches!(end, crate::process::StepEnd::Exited(status) if status.success()));
            None
        })
        .await;
        assert_eq!(ending, None);
        log
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn checks_out_a_private_repo_with_the_lease_clone_token_and_leaves_no_trace() {
        let scratch = std::env::temp_dir().join(format!("garimpo-job-{}", uuid::Uuid::new_v4()));
        let author = scratch.join("author");
        let root = scratch.join("root");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("README"), "private\n").unwrap();
        git(&author, &["add", "README"]);
        git(&author, &["commit", "--quiet", "-m", "private"]);
        let sha = git(&author, &["rev-parse", "HEAD"]);
        let served = root.join("lorenzolfm/private.git");
        git(
            &scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &served.to_string_lossy()],
        );
        git(&served, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        let (base, _trace) = private_git_server(root);

        let anonymous = scratch.join("anonymous");
        std::fs::create_dir(&anonymous).unwrap();
        assert!(crate::job::clone_auth(&base, None, None).unwrap().is_none());
        let (ending, log) = check_out_into(&anonymous, &base, &sha, None).await;
        assert!(
            matches!(
                ending,
                Some(crate::job::Ending::Complete(
                    crate::proto::complete_job_request::Outcome::Failed(_)
                ))
            ),
            "{ending:?}"
        );
        assert!(log.contains("could not read Username"), "{log}");

        let leased = scratch.join("leased");
        std::fs::create_dir(&leased).unwrap();
        let auth = crate::job::clone_auth(
            &base,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            Some(FILE_TOKEN),
        )
        .unwrap()
        .unwrap();
        assert_eq!(auth.credential, crate::job::Credential::LeaseCloneToken);
        let (ending, log) = check_out_into(&leased, &base, &sha, Some(&auth.git)).await;
        assert_eq!(ending, None, "{log}");
        let source = leased.join("src");
        assert_eq!(std::fs::read_to_string(source.join("README")).unwrap(), "private\n");
        assert_eq!(git(&source, &["rev-parse", "HEAD"]), sha);

        let secrets = auth.git.mask_secrets();
        let [token, encoded] = secrets.each_ref().map(crate::secrets::SecretValue::expose);
        let step_log = job_step(
            &leased,
            &[
                "sh",
                "-c",
                "env; git config --list --show-origin; grep -r -F -l -e \"$1\" -e \"$2\" . || \
                 echo no token on disk",
                "sh",
                token,
                encoded,
            ],
        )
        .await;
        assert!(step_log.contains("HOME="), "{step_log}");
        assert!(step_log.contains("no token on disk"), "{step_log}");
        for leak in [token, encoded, FILE_TOKEN] {
            assert!(!log.contains(leak), "{log}");
            assert!(!step_log.contains(leak), "{step_log}");
        }
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn prefers_the_lease_clone_token_and_falls_back_to_the_token_file() {
        let leased = crate::job::clone_auth(
            "https://github.com",
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            Some(FILE_TOKEN),
        )
        .unwrap()
        .unwrap();
        assert_eq!(leased.credential, crate::job::Credential::LeaseCloneToken);
        assert_eq!(leased.git.token_secret().expose(), CLONE_TOKEN);

        let file =
            crate::job::clone_auth("https://github.com", None, Some(FILE_TOKEN)).unwrap().unwrap();
        assert_eq!(file.credential, crate::job::Credential::GithubTokenFile);
        assert_eq!(file.git.token_secret().expose(), FILE_TOKEN);

        assert!(crate::job::clone_auth("https://github.com", None, None).unwrap().is_none());
        assert!(
            crate::job::clone_auth(
                "file:///srv/git",
                Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
                Some(FILE_TOKEN),
            )
            .unwrap()
            .is_none()
        );
        assert!(
            crate::job::clone_auth(
                "https://github.com",
                Some(crate::secrets::SecretValue::new("ghs_bad token")),
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn complete_retry_action_strips_rejected_stats_once_and_stops_on_permanent_errors() {
        let invalid = tonic::Status::invalid_argument("stats.log_bytes_lost out of range");
        assert_eq!(
            crate::job::complete_retry_action(&invalid, true, 1),
            crate::job::CompleteRetryAction::RetryWithoutStats,
        );
        assert_eq!(
            crate::job::complete_retry_action(&invalid, false, 1),
            crate::job::CompleteRetryAction::Stop,
        );

        let stale = tonic::Status::failed_precondition("stale lease");
        assert_eq!(
            crate::job::complete_retry_action(&stale, true, 1),
            crate::job::CompleteRetryAction::Stop,
        );

        let transient = tonic::Status::unavailable("server restarting");
        assert_eq!(
            crate::job::complete_retry_action(&transient, true, 1),
            crate::job::CompleteRetryAction::RetryAfterBackoff(crate::job::COMPLETE_BACKOFF),
        );
        assert_eq!(
            crate::job::complete_retry_action(&transient, false, crate::job::COMPLETE_ATTEMPTS),
            crate::job::CompleteRetryAction::Stop,
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn git_mirror_caches_same_commit_without_network_and_negotiates_incremental_deltas() {
        let scratch = std::env::temp_dir().join(format!("garimpo-mirror-{}", uuid::Uuid::new_v4()));
        let author = scratch.join("author");
        let root = scratch.join("root");
        let mirror_dir = scratch.join("shared-mirror.git");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(root.join("lorenzolfm")).unwrap();

        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("README"), "v1\n").unwrap();
        git(&author, &["add", "README"]);
        git(&author, &["commit", "--quiet", "-m", "v1"]);
        let sha1 = git(&author, &["rev-parse", "HEAD"]);

        std::fs::write(author.join("README"), "v2\n").unwrap();
        git(&author, &["add", "README"]);
        git(&author, &["commit", "--quiet", "-m", "v2"]);
        let sha2 = git(&author, &["rev-parse", "HEAD"]);

        let served = root.join("lorenzolfm/private.git");
        git(
            &scratch,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &served.to_string_lossy()],
        );
        git(&served, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        let (base, trace) = private_git_server(root);
        let auth = crate::job::clone_auth(
            &base,
            Some(crate::secrets::SecretValue::new(CLONE_TOKEN)),
            None,
        )
        .unwrap()
        .unwrap();
        let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));

        let job1 = scratch.join("job1");
        std::fs::create_dir(&job1).unwrap();
        let (ending, log) = check_out_with_mirror(
            &job1,
            mirror_dir.clone(),
            std::sync::Arc::clone(&lock),
            &base,
            &sha1,
            Some(&auth.git),
        )
        .await;
        assert_eq!(ending, None, "{log}");
        assert_eq!(std::fs::read_to_string(job1.join("src/README")).unwrap(), "v1\n");
        let after_first = trace.request_count();
        assert!(after_first > 0);

        let job2 = scratch.join("job2");
        std::fs::create_dir(&job2).unwrap();
        let (ending, log) = check_out_with_mirror(
            &job2,
            mirror_dir.clone(),
            std::sync::Arc::clone(&lock),
            &base,
            &sha1,
            Some(&auth.git),
        )
        .await;
        assert_eq!(ending, None, "{log}");
        assert_eq!(std::fs::read_to_string(job2.join("src/README")).unwrap(), "v1\n");
        assert_eq!(trace.request_count(), after_first, "cached commit must not hit remote");

        let bodies_before = trace.upload_pack_bodies().len();
        let job3 = scratch.join("job3");
        std::fs::create_dir(&job3).unwrap();
        let (ending, log) = check_out_with_mirror(
            &job3,
            mirror_dir.clone(),
            std::sync::Arc::clone(&lock),
            &base,
            &sha2,
            Some(&auth.git),
        )
        .await;
        assert_eq!(ending, None, "{log}");
        assert_eq!(std::fs::read_to_string(job3.join("src/README")).unwrap(), "v2\n");
        let bodies = trace.upload_pack_bodies();
        assert!(bodies.len() > bodies_before);
        let expected_have = format!("have {sha1}");
        assert!(
            bodies[bodies_before..]
                .iter()
                .any(|body| { String::from_utf8_lossy(body).contains(&expected_have) }),
            "incremental fetch must advertise cached commit via `have {sha1}`"
        );

        let mirror_config = std::fs::read_to_string(mirror_dir.join("config")).unwrap();
        for secret in auth.git.mask_secrets() {
            assert!(!mirror_config.contains(secret.expose()));
        }

        let preexisting = scratch.join("preexisting-mirror.git");
        git(&scratch, &["init", "--bare", "--quiet", &preexisting.to_string_lossy()]);
        let job4 = scratch.join("job4");
        std::fs::create_dir(&job4).unwrap();
        let (ending, log) = check_out_with_mirror(
            &job4,
            preexisting,
            std::sync::Arc::clone(&lock),
            &base,
            &sha2,
            Some(&auth.git),
        )
        .await;
        assert_eq!(ending, None, "{log}");
        assert_eq!(std::fs::read_to_string(job4.join("src/README")).unwrap(), "v2\n");

        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[tokio::test]
    async fn check_out_stops_while_waiting_for_mirror_lock() {
        let scratch = std::env::temp_dir().join(format!("garimpo-lock-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).unwrap();
        let dir = scratch.join("src");
        let env = crate::job::job_env(&scratch, &scratch);
        let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let held = lock.lock().await;
        let checkout = crate::job::Checkout {
            url: "https://example.invalid/owner/repo.git".to_owned(),
            sha: "0123456789abcdef0123456789abcdef01234567",
            parent: &scratch,
            dir: &dir,
            mirror: crate::job::MirrorCheckout {
                dir: scratch.join("mirror.git"),
                lock: std::sync::Arc::clone(&lock),
            },
            env: &env,
            auth: None,
        };
        let shutdown = tokio_util::sync::CancellationToken::new();
        shutdown.cancel();
        let (logs, _receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            shutdown,
            tokio::time::Instant::now() + std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let ending = crate::job::check_out(
            &checkout,
            &logs,
            &mut stopper,
            std::time::Duration::from_mins(1),
        )
        .await;
        assert_eq!(ending, Some(crate::job::Ending::Abandon(crate::process::StopCause::Shutdown)));
        drop(held);
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn git_step_label_skips_config_and_git_dir_flags() {
        let fetch_argv: Vec<String> = [
            "git",
            "-c",
            "gc.autoDetach=false",
            "--git-dir",
            "/var/lib/garimpo-worker/cache/git/abc.git",
            "fetch",
            "--no-tags",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(crate::job::git_step_label(&fetch_argv), "git fetch");

        let checkout_argv: Vec<String> =
            ["git", "checkout", "--quiet", "--detach"].into_iter().map(str::to_owned).collect();
        assert_eq!(crate::job::git_step_label(&checkout_argv), "git checkout");
    }

    #[derive(Clone, Default)]
    struct MockJobBackend {
        completed: std::sync::Arc<std::sync::Mutex<Vec<crate::proto::CompleteJobRequest>>>,
        flake_reports:
            std::sync::Arc<std::sync::Mutex<Vec<crate::proto::ReportRunFlakeChecksRequest>>>,
        completed_at: std::sync::Arc<std::sync::Mutex<Vec<tokio::time::Instant>>>,
    }

    impl MockJobBackend {
        fn completed_requests(&self) -> Vec<crate::proto::CompleteJobRequest> {
            self.completed.lock().unwrap().clone()
        }

        fn flake_report_requests(&self) -> Vec<crate::proto::ReportRunFlakeChecksRequest> {
            self.flake_reports.lock().unwrap().clone()
        }

        fn completed_instants(&self) -> Vec<tokio::time::Instant> {
            self.completed_at.lock().unwrap().clone()
        }
    }

    impl crate::job::JobBackend for MockJobBackend {
        fn start_logs(
            &self,
            _job_id: i64,
            _lease_id: i64,
        ) -> (crate::upload::Sender, tokio::task::JoinHandle<crate::upload::Uploaded>) {
            let (sender, mut receiver) = crate::upload::channel();
            let handle = tokio::spawn(async move {
                while receiver.recv().await.is_some() {}
                crate::upload::Uploaded {
                    end: crate::upload::End::Uploaded,
                    dropped_bytes: 0,
                    duration: Some(std::time::Duration::from_millis(1)),
                }
            });
            (sender, handle)
        }

        fn start_lease_keeper(
            &self,
            _job_id: i64,
            _lease_id: i64,
            _ttl: std::time::Duration,
        ) -> tokio::task::JoinHandle<crate::process::StopCause> {
            tokio::spawn(std::future::pending())
        }

        fn send_complete_job(
            &self,
            request: crate::proto::CompleteJobRequest,
        ) -> impl std::future::Future<Output = crate::job::CompleteResult> + Send {
            self.completed_at.lock().unwrap().push(tokio::time::Instant::now());
            self.completed.lock().unwrap().push(request);
            std::future::ready(Ok(crate::proto::CompleteJobResponse { job: None, run: None }))
        }

        fn send_report_run_flake_checks(
            &self,
            request: crate::proto::ReportRunFlakeChecksRequest,
        ) -> impl std::future::Future<Output = crate::job::FlakeReportResult> + Send {
            self.flake_reports.lock().unwrap().push(request);
            std::future::ready(Ok(crate::proto::ReportRunFlakeChecksResponse { updated: true }))
        }
    }

    fn test_context(
        state_dir: &std::path::Path,
        git_base_url: String,
        command: Vec<String>,
        nix_binary: String,
    ) -> std::sync::Arc<crate::agent::Context> {
        let jobs_dir = state_dir.join(crate::agent::JOBS_DIR);
        let git_cache_dir =
            state_dir.join(crate::agent::CACHE_DIR).join(crate::agent::GIT_CACHE_DIR);
        std::fs::create_dir_all(&jobs_dir).unwrap();
        std::fs::create_dir_all(&git_cache_dir).unwrap();
        let channel = tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy();
        let mut header: tonic::metadata::MetadataValue<tonic::metadata::Ascii> =
            "Bearer test-token".parse().unwrap();
        header.set_sensitive(true);
        let bearer = crate::agent::Bearer(header);
        let options = crate::options::RunOptions {
            server: "http://127.0.0.1:1".to_owned(),
            name: "test-worker".to_owned(),
            state_dir: state_dir.to_path_buf(),
            token_file: None,
            github_token_file: None,
            max_concurrency: std::num::NonZeroU16::new(2).unwrap(),
            labels: Vec::new(),
            command,
            git_base_url,
            lease_ttl: std::time::Duration::from_secs(30),
            job_timeout: std::time::Duration::from_secs(60),
        };
        std::sync::Arc::new(crate::agent::Context {
            client: crate::proto::worker_service_client::WorkerServiceClient::with_interceptor(
                channel, bearer,
            ),
            options,
            jobs_dir,
            git_cache_dir,
            git_mirrors: crate::agent::GitMirrorLocks::default(),
            flake_checks: crate::agent::FlakeChecksCache::default(),
            flake_probe_permits: std::sync::Arc::new(tokio::sync::Semaphore::new(
                crate::agent::FLAKE_PROBE_CONCURRENCY_MAX,
            )),
            flake_probes: crate::agent::FlakeProbeTasks::default(),
            nix_binary,
            github_token: None,
            shutdown: tokio_util::sync::CancellationToken::new(),
            draining: std::sync::atomic::AtomicBool::new(false),
            active_jobs: std::sync::atomic::AtomicU32::new(0),
        })
    }

    fn test_assignment(
        job_id: i64,
        lease_id: i64,
        run_id: i64,
        head_sha: &str,
        root_flake_has_x86_64_linux_checks: Option<bool>,
    ) -> crate::proto::LeasedJobAssignment {
        crate::proto::LeasedJobAssignment {
            job: Some(crate::proto::Job {
                id: job_id,
                run_id,
                name: "build".to_owned(),
                kind: i32::from(crate::proto::JobKind::Step),
                state: i32::from(crate::proto::JobState::Running),
                depends_on: Vec::new(),
                required_arch: i32::from(crate::proto::WorkerArch::X8664),
                required_labels: Vec::new(),
                spec_json: "{}".to_owned(),
                attempt: 1,
                max_attempts: 1,
                worker_id: Some(1),
                lease_id,
                lease_expires_at: None,
                exit_code: None,
                summary_markdown: None,
                created_at: None,
                started_at: None,
                github_check_run_id: None,
                finished_at: None,
                updated_at: None,
            }),
            run: Some(crate::proto::Run {
                id: run_id,
                project_id: 1,
                trigger_event: i32::from(crate::proto::RunTriggerEvent::Push),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: head_sha.to_owned(),
                base_sha: None,
                pr_number: None,
                actor: "tester".to_owned(),
                state: i32::from(crate::proto::RunState::Running),
                cancel_reason: None,
                version: 1,
                created_at: None,
                started_at: None,
                finished_at: None,
                updated_at: None,
                root_flake_has_x86_64_linux_checks,
            }),
            lease_id,
            lease_expires_at: None,
            secrets: Vec::new(),
            project: Some(crate::proto::Project {
                id: 1,
                slug: "flake-demo".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "flake-demo".to_owned(),
                github_repo_id: None,
                installation_id: None,
                visibility: i32::from(crate::proto::ProjectVisibility::Public),
                trust_policy: None,
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                created_at: None,
                updated_at: None,
                managed_in_git: false,
                last_run_has_x86_64_linux_checks: None,
                mode: i32::from(crate::proto::ProjectMode::Gate),
            }),
            clone_token: None,
        }
    }

    fn setup_flake_bare_repo(root: &std::path::Path) -> (String, String) {
        let author = root.join("author");
        let repos = root.join("repos");
        std::fs::create_dir_all(&author).unwrap();
        std::fs::create_dir_all(repos.join("lorenzolfm")).unwrap();
        git(&author, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(author.join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        git(&author, &["add", "flake.nix"]);
        git(&author, &["commit", "--quiet", "-m", "init"]);
        let sha = git(&author, &["rev-parse", "HEAD"]);
        let bare = repos.join("lorenzolfm/flake-demo.git");
        git(
            root,
            &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
        );
        (format!("file://{}", repos.display()), sha)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn slow_nix_probe_runs_async_completes_fast_and_warms_worker_cache() {
        use std::os::unix::fs::PermissionsExt as _;

        let root =
            std::env::temp_dir().join(format!("garimpo-async-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let (git_base, sha) = setup_flake_bare_repo(&root);
        let calls_file = root.join("nix-calls.log");
        let build_exit_marker = root.join("build-exited");
        let fake_nix = root.join("fake-nix.sh");
        std::fs::write(
            &fake_nix,
            format!(
                "#!/bin/sh\necho called >> '{}'\nsleep 2\nprintf 'true\\n'\n",
                calls_file.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let state_dir = root.join("state");
        let build_script = format!("touch '{}'", build_exit_marker.display());
        let context = test_context(
            &state_dir,
            git_base,
            vec!["sh".to_owned(), "-c".to_owned(), build_script],
            fake_nix.to_string_lossy().into_owned(),
        );
        let backend = MockJobBackend::default();

        let job1 = test_assignment(10, 1, 100, &sha, None);
        let run_started = tokio::time::Instant::now();
        crate::job::run_with_backend(&context, job1, backend.clone()).await;
        let slot_released_at = tokio::time::Instant::now();
        assert!(build_exit_marker.exists(), "build step must have executed");
        let completed_reqs = backend.completed_requests();
        assert_eq!(completed_reqs.len(), 1);
        assert_eq!(
            completed_reqs[0].stats.as_ref().and_then(|s| s.root_flake_has_x86_64_linux_checks),
            None
        );
        let completed_at = backend.completed_instants()[0];
        assert!(
            slot_released_at.duration_since(completed_at) < std::time::Duration::from_millis(100),
            "slot release after CompleteJob must be immediate"
        );
        let total_elapsed = slot_released_at.duration_since(run_started);
        assert!(
            total_elapsed < std::time::Duration::from_millis(1500),
            "CompleteJob and slot release waited {total_elapsed:?} for 2s fake nix probe"
        );

        context.flake_probes.drain().await;

        let reports = backend.flake_report_requests();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].run_id, 100);
        assert!(reports[0].root_flake_has_x86_64_linux_checks);
        let scratch1 = context.jobs_dir.join("job-10-lease-1");
        assert!(!scratch1.exists(), "background probe must remove scratch dir");
        let calls = std::fs::read_to_string(&calls_file).unwrap();
        assert_eq!(calls.lines().count(), 1);

        let job2 = test_assignment(11, 2, 101, &sha, None);
        crate::job::run_with_backend(&context, job2, backend.clone()).await;
        context.flake_probes.drain().await;

        let completed_reqs = backend.completed_requests();
        assert_eq!(completed_reqs.len(), 2);
        assert_eq!(
            completed_reqs[1].stats.as_ref().and_then(|s| s.root_flake_has_x86_64_linux_checks),
            Some(true)
        );
        assert_eq!(backend.flake_report_requests().len(), 1);
        let calls_after = std::fs::read_to_string(&calls_file).unwrap();
        assert_eq!(calls_after.lines().count(), 1, "cache hit must spawn zero nix processes");
        assert!(!context.jobs_dir.join("job-11-lease-2").exists());

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn skips_nix_probe_when_assignment_run_already_has_flake_checks() {
        use std::os::unix::fs::PermissionsExt as _;

        let root =
            std::env::temp_dir().join(format!("garimpo-skip-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let (git_base, sha) = setup_flake_bare_repo(&root);
        let calls_file = root.join("nix-calls.log");
        let fake_nix = root.join("fake-nix.sh");
        std::fs::write(
            &fake_nix,
            format!("#!/bin/sh\necho called >> '{}'\nprintf 'true\\n'\n", calls_file.display()),
        )
        .unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let state_dir = root.join("state");
        let context = test_context(
            &state_dir,
            git_base,
            vec!["true".to_owned()],
            fake_nix.to_string_lossy().into_owned(),
        );
        let backend = MockJobBackend::default();

        let job = test_assignment(20, 1, 200, &sha, Some(true));
        crate::job::run_with_backend(&context, job, backend.clone()).await;
        context.flake_probes.drain().await;

        assert!(!calls_file.exists(), "known run flake checks must spawn zero nix processes");
        assert_eq!(backend.flake_report_requests(), []);
        assert!(!context.jobs_dir.join("job-20-lease-1").exists());

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shutdown_cancels_running_background_probe_and_cleans_up_scratch() {
        use std::os::unix::fs::PermissionsExt as _;

        let root =
            std::env::temp_dir().join(format!("garimpo-shutdown-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let (git_base, sha) = setup_flake_bare_repo(&root);
        let started_marker = root.join("probe-started");
        let fake_nix = root.join("fake-nix-hang.sh");
        std::fs::write(
            &fake_nix,
            format!(
                "#!/bin/sh\ntouch '{}'\nsleep 30\nprintf 'true\\n'\n",
                started_marker.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let state_dir = root.join("state");
        let context = test_context(
            &state_dir,
            git_base,
            vec!["true".to_owned()],
            fake_nix.to_string_lossy().into_owned(),
        );
        let backend = MockJobBackend::default();

        let job = test_assignment(30, 1, 300, &sha, None);
        crate::job::run_with_backend(&context, job, backend.clone()).await;

        let wait_started = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !started_marker.exists() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(wait_started.is_ok(), "background probe did not start in time");

        let scratch = context.jobs_dir.join("job-30-lease-1");
        assert!(scratch.exists(), "scratch dir must be owned by running background probe");

        let cancel_started = tokio::time::Instant::now();
        context.shutdown.cancel();
        context.flake_probes.drain().await;
        assert!(
            cancel_started.elapsed() < std::time::Duration::from_secs(2),
            "shutdown must terminate running background probe promptly"
        );
        assert!(!scratch.exists(), "shutdown must remove transferred scratch dir");
        assert_eq!(backend.flake_report_requests(), []);

        std::fs::remove_dir_all(&root).unwrap();
    }
}
