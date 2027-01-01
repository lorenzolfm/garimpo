fn run_git(dir: &std::path::Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(["-c", "user.name=garimpo", "-c", "user.email=garimpo@example.invalid"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

pub(super) fn create_bare_repo(root: &std::path::Path, owner: &str, repo: &str) -> String {
    let author = root.join("author");
    std::fs::create_dir_all(&author).unwrap();
    run_git(&author, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(author.join("README.md"), "test repo\n").unwrap();
    run_git(&author, &["add", "README.md"]);
    run_git(&author, &["commit", "--quiet", "-m", "initial"]);
    let sha = run_git(&author, &["rev-parse", "HEAD"]);
    let owner_dir = root.join(owner);
    std::fs::create_dir_all(&owner_dir).unwrap();
    let bare = owner_dir.join(format!("{repo}.git"));
    run_git(
        root,
        &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
    );
    sha
}

pub(super) fn spawn_worker(
    grpc_url: &str,
    state_dir: &std::path::Path,
    token_file: Option<std::path::PathBuf>,
    git_root: &std::path::Path,
    command: Vec<String>,
) -> (
    tokio_util::sync::CancellationToken,
    tokio::task::JoinHandle<Result<(), garimpo_worker::agent::Error>>,
) {
    spawn_named_worker("test-worker", grpc_url, state_dir, token_file, git_root, command)
}

pub(super) fn spawn_named_worker(
    name: &str,
    grpc_url: &str,
    state_dir: &std::path::Path,
    token_file: Option<std::path::PathBuf>,
    git_root: &std::path::Path,
    command: Vec<String>,
) -> (
    tokio_util::sync::CancellationToken,
    tokio::task::JoinHandle<Result<(), garimpo_worker::agent::Error>>,
) {
    spawn_worker_with_ttl(
        name,
        grpc_url,
        state_dir,
        token_file,
        git_root,
        command,
        std::time::Duration::from_secs(3),
    )
}

pub(super) fn spawn_worker_with_ttl(
    name: &str,
    grpc_url: &str,
    state_dir: &std::path::Path,
    token_file: Option<std::path::PathBuf>,
    git_root: &std::path::Path,
    command: Vec<String>,
    lease_ttl: std::time::Duration,
) -> (
    tokio_util::sync::CancellationToken,
    tokio::task::JoinHandle<Result<(), garimpo_worker::agent::Error>>,
) {
    let options = garimpo_worker::options::RunOptions {
        role: garimpo_worker::options::Role::Server(garimpo_worker::node::Config::default()),
        pause_file: None,
        server: grpc_url.to_owned(),
        name: name.to_owned(),
        state_dir: state_dir.to_path_buf(),
        token_file,
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::new(2).unwrap(),
        labels: Vec::new(),
        command,
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl,
        job_timeout: std::time::Duration::from_mins(1),
        nix_binary: "nix".to_owned(),
        nix_eval_jobs_binary: "nix-eval-jobs".to_owned(),
        nix_cores: None,
        nix_max_jobs: None,
        cache_url: None,
        bind_interface: None,
        bind_address: None,
        caffeinate_per_job: None,
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        ci_slot_memory_mib: garimpo_worker::options::CI_SLOT_MEMORY_DEFAULT,
        batch: None,
        gate: None,
        nix_gc: None,
        nix_daemon_cgroup: None,
        nix_daemon_observer: None,
        owner_active_cmd: None,
        budget: None,
    };
    let runtime_env = garimpo_worker::secrets::WorkerRuntimeEnv {
        nix_remote: Some("local".to_owned()),
        ..garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal()
    };
    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker_shutdown = shutdown.clone();
    let handle = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        runtime_env,
        std::time::Duration::from_millis(50),
        worker_shutdown,
    ));
    (shutdown, handle)
}

pub(super) fn host_arch() -> crate::proto::worker_arch_input::Arch {
    match garimpo_worker::HostInfo::detect().unwrap().nix_system() {
        garimpo_worker::NixSystem::X86_64Linux
        | garimpo_worker::NixSystem::X86_64Darwin
        | garimpo_worker::NixSystem::I686Linux => crate::proto::worker_arch_input::Arch::X8664(()),
        garimpo_worker::NixSystem::Aarch64Linux | garimpo_worker::NixSystem::Aarch64Darwin => {
            crate::proto::worker_arch_input::Arch::Aarch64(())
        },
    }
}
