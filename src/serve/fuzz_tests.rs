use sha2::Digest as _;
use std::os::unix::fs::PermissionsExt as _;

type ControlClient =
    crate::proto::control_service_client::ControlServiceClient<tonic::transport::Channel>;
type WorkerClient =
    crate::proto::worker_service_client::WorkerServiceClient<tonic::transport::Channel>;
type ProjectsClient =
    crate::proto::projects_service_client::ProjectsServiceClient<tonic::transport::Channel>;
type RunsClient = crate::proto::runs_service_client::RunsServiceClient<tonic::transport::Channel>;

const FUZZ_PROJECT_TOML: &str = r#"
[project]
slug = "fuzzdemo"
repo_url = "https://github.com/lorenzolfm/fuzzdemo"
default_branch = "main"

[[fuzz_targets]]
name = "cbor_reader"
image = "ghcr.io/lorenzolfm/fuzzdemo:latest"
binary = "/usr/local/bin/fuzz_cbor_reader"
seed_corpus_dir = "/seeds/cbor_reader"
max_len = 4096
timeout_seconds = 10
default_duration_seconds = 30
cpu_millicores = 1500
memory_mib = 2048
"#;

const TEST_HEAD_SHA: &str = "0123456789abcdef0123456789abcdef01234567";

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("garimpo-fuzz-e2e-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

fn write_executable(path: &std::path::Path, script: &str) {
    std::fs::write(path, script).unwrap();
    let mut perms = std::fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).unwrap();
}

fn create_local_bare_repo(root: &std::path::Path, owner: &str, repo: &str) -> String {
    let author = root.join(format!("author-{owner}-{repo}"));
    let bare = root.join(owner).join(format!("{repo}.git"));
    std::fs::create_dir_all(&author).unwrap();
    std::fs::create_dir_all(root.join(owner)).unwrap();
    let run_git = |cwd: &std::path::Path, args: &[&str]| -> String {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    run_git(&author, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(author.join("README.md"), "fuzzdemo\n").unwrap();
    run_git(&author, &["add", "README.md"]);
    run_git(&author, &["commit", "--quiet", "-m", "initial"]);
    let head = run_git(&author, &["rev-parse", "HEAD"]);
    run_git(
        root,
        &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
    );
    run_git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
    head
}

fn bearer_request<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.metadata_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request
}

async fn setup_fuzz_project(
    projects: &mut ProjectsClient,
) -> (crate::proto::DomainProject, crate::proto::Target) {
    let upserted = projects
        .upsert_domain_project(crate::proto::UpsertDomainProjectRequest {
            slug: "fuzzdemo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "fuzzdemo".to_owned(),
            github_repo_id: 90_253,
            installation_id: 42,
            default_branch: "main".to_owned(),
            visibility: Some(crate::proto::ProjectVisibilityChoice {
                visibility: Some(crate::proto::project_visibility_choice::Visibility::Private(())),
            }),
            trust_policy: Some(crate::proto::TrustPolicyChoice {
                policy: Some(crate::proto::trust_policy_choice::Policy::AnyAuthor(())),
            }),
            default_labels: vec!["homelab".to_owned()],
            config_override_toml: None,
            enabled: true,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    let synced = projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: upserted.slug.clone(),
            config_toml: FUZZ_PROJECT_TOML.to_owned(),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(synced.targets.len(), 1);
    (synced.project.unwrap(), synced.targets.into_iter().next().unwrap())
}

fn local_worker_env() -> garimpo_worker::secrets::WorkerRuntimeEnv {
    garimpo_worker::secrets::WorkerRuntimeEnv {
        nix_remote: Some("local".to_owned()),
        ..garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal()
    }
}

async fn start_worker(
    control: &mut ControlClient,
    grpc_url: &str,
    name: &str,
    state_dir: &std::path::Path,
    git_root: &std::path::Path,
    batch: Option<garimpo_worker::options::BatchConfig>,
    lease_ttl: std::time::Duration,
) -> (
    tokio_util::sync::CancellationToken,
    tokio::task::JoinHandle<Result<(), garimpo_worker::agent::Error>>,
) {
    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: Some(name.to_owned()),
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    std::fs::create_dir_all(state_dir).unwrap();
    let token_file = state_dir.join("pairing-token");
    std::fs::write(&token_file, format!("{}\n", pairing.token)).unwrap();

    let options = garimpo_worker::options::RunOptions {
        role: garimpo_worker::options::Role::Server(garimpo_worker::node::Config::default()),
        pause_file: None,
        server: grpc_url.to_owned(),
        name: name.to_owned(),
        state_dir: state_dir.to_path_buf(),
        token_file: Some(token_file),
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::MIN,
        labels: Vec::new(),
        command: vec!["true".to_owned()],
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl,
        job_timeout: std::time::Duration::from_secs(60),
        nix_binary: "/nonexistent/garimpo-no-nix".to_owned(),
        nix_eval_jobs_binary: "/nonexistent/garimpo-no-nix-eval-jobs".to_owned(),
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        ci_slot_memory_mib: garimpo_worker::options::CI_SLOT_MEMORY_DEFAULT,
        batch,
        gate: None,
        nix_daemon_cgroup: None,
        nix_daemon_observer: None,
        owner_active_cmd: None,
        nix_gc: None,
        budget: None,
    };
    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker_shutdown = shutdown.clone();
    let handle = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        local_worker_env(),
        std::time::Duration::from_millis(50),
        worker_shutdown,
    ));
    (shutdown, handle)
}

async fn trigger_fuzz_run(
    runs: &mut RunsClient,
    project_public_id: &str,
    target_public_id: &str,
    head_sha: &str,
    mut spec_json: serde_json::Value,
) -> (crate::proto::DomainRun, crate::proto::DomainJob) {
    spec_json["env"]["PATH"] = serde_json::Value::String(local_worker_env().path);
    let response = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: project_public_id.to_owned(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::Manual(())),
            }),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: head_sha.to_owned(),
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::TriggerJobInput {
                name: "fuzz:cbor_reader".to_owned(),
                kind: Some(crate::proto::JobKindChoice {
                    kind: Some(crate::proto::job_kind_choice::Kind::Fuzz(())),
                }),
                target_public_id: Some(target_public_id.to_owned()),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchChoice {
                    arch: Some(crate::proto::worker_arch_choice::Arch::X8664(())),
                }),
                required_labels: vec!["homelab".to_owned()],
                spec_json: spec_json.to_string(),
                max_attempts: Some(1),
            }],
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.jobs.len(), 1);
    (response.run.unwrap(), response.jobs.into_iter().next().unwrap())
}

async fn wait_for_run_terminal(
    runs: &mut RunsClient,
    run_public_id: &str,
    timeout: std::time::Duration,
) -> crate::proto::RunsServiceGetRunResponse {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let got = runs
            .get_run(crate::proto::RunsServiceGetRunRequest { public_id: run_public_id.to_owned() })
            .await
            .unwrap()
            .into_inner();
        let state = crate::proto::RunState::try_from(got.run.as_ref().unwrap().state).unwrap();
        if matches!(
            state,
            crate::proto::RunState::Succeeded
                | crate::proto::RunState::Failed
                | crate::proto::RunState::Cancelled
        ) {
            return got;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for run {run_public_id} to reach terminal state (last={state:?})"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

async fn wait_for_file(path: &std::path::Path, timeout: std::time::Duration) {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if path.exists() {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for marker file {}",
            path.display()
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

async fn read_artifact_payload(
    runs: &mut RunsClient,
    artifact_public_id: &str,
) -> (crate::proto::JobArtifact, Vec<u8>) {
    let mut stream = runs
        .get_artifact_payload(crate::proto::GetArtifactPayloadRequest {
            artifact_public_id: artifact_public_id.to_owned(),
        })
        .await
        .unwrap()
        .into_inner();
    let mut artifact = None;
    let mut payload = Vec::new();
    while let Some(message) = stream.message().await.unwrap() {
        match message.payload.unwrap() {
            crate::proto::get_artifact_payload_response::Payload::Artifact(meta) => {
                assert!(artifact.is_none());
                artifact = Some(meta);
            },
            crate::proto::get_artifact_payload_response::Payload::Chunk(chunk) => {
                payload.extend_from_slice(&chunk);
            },
        }
    }
    (artifact.expect("stream must start with artifact metadata"), payload)
}

#[tokio::test(flavor = "multi_thread")]
async fn fuzz_target_planted_crash_reads_back_and_second_run_reuses_corpus() {
    let served = crate::testing::Served::start().await.unwrap();
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut projects = ProjectsClient::new(channel.clone());
    let mut runs = RunsClient::new(channel);

    let (project, target) = setup_fuzz_project(&mut projects).await;
    let temp = TempDir::new("crash-and-corpus");
    let git_root = temp.path().join("git");
    std::fs::create_dir_all(&git_root).unwrap();
    let state_dir = temp.path().join("worker-state");
    let data_dir = temp.path().join("worker-data");

    let planted_bytes: &[u8] = b"\xde\xad\xbe\xefplanted-crash\x00\xff";
    let planted_sha256: [u8; 32] = sha2::Sha256::digest(planted_bytes).into();
    let planted_hex = artifacts::layout::Sha256Hex::digest(planted_bytes).as_str().to_owned();
    let planted_source = temp.path().join("planted-crash.bin");
    std::fs::write(&planted_source, planted_bytes).unwrap();

    let crash_script = temp.path().join("fuzz-crash.sh");
    write_executable(
        &crash_script,
        &format!(
            "#!/bin/sh\n\
             set -eu\n\
             CORPUS=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/corpus/$GARIMPO_TARGET\"\n\
             CRASHES=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/crashes/$GARIMPO_RUN_ID\"\n\
             mkdir -p \"$CORPUS\" \"$CRASHES\"\n\
             printf 'run1-corpus-entry' > \"$CORPUS/seed-from-run1.bin\"\n\
             cp '{}' \"$CRASHES/cbor_reader-01234567-panic-{planted_hex}\"\n\
             echo '#1024\tNEW    cov: 42 ft: 88 corp: 1/17b exec/s: 512 rss: 64Mb'\n\
             echo 'thread panicked at planted crash'\n\
             exit 77\n",
            planted_source.display(),
        ),
    );

    let (shutdown, worker_task) = start_worker(
        &mut control,
        &served.grpc_url,
        "fuzz-worker-1",
        &state_dir,
        &git_root,
        Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Local,
            data_dir: data_dir.clone(),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        std::time::Duration::from_secs(10),
    )
    .await;

    let (first_run, job1) = trigger_fuzz_run(
        &mut runs,
        &project.public_id,
        &target.public_id,
        TEST_HEAD_SHA,
        serde_json::json!({
            "command": [crash_script.to_string_lossy()],
            "duration_seconds": 15,
        }),
    )
    .await;
    let enriched_spec: serde_json::Value = serde_json::from_str(&job1.spec_json).unwrap();
    assert_eq!(enriched_spec["target"], "cbor_reader");
    assert_eq!(enriched_spec["cpu_millicores"], 1500);
    assert_eq!(enriched_spec["memory_mib"], 2048);
    assert_eq!(enriched_spec["image"], "ghcr.io/lorenzolfm/fuzzdemo:latest");
    assert_eq!(enriched_spec["seed_corpus_dir"], "/seeds/cbor_reader");

    let first_run_final =
        wait_for_run_terminal(&mut runs, &first_run.public_id, std::time::Duration::from_secs(20))
            .await;
    assert_eq!(
        first_run_final.run.as_ref().unwrap().state,
        i32::from(crate::proto::RunState::Failed)
    );
    assert_eq!(first_run_final.jobs.len(), 1);
    let final_job1 = &first_run_final.jobs[0];
    assert_eq!(final_job1.state, i32::from(crate::proto::JobState::Crashed));
    assert_eq!(final_job1.exit_code, Some(77));
    let summary1: serde_json::Value = serde_json::from_str(&final_job1.summary_json).unwrap();
    assert_eq!(summary1["crash_count"], 1);
    assert_eq!(summary1["corpus_files"], 1);
    assert_eq!(summary1["executions"], 1024);

    let listed1 = runs
        .list_artifacts(crate::proto::ListArtifactsRequest {
            run_public_id: first_run.public_id.clone(),
            kind: None,
            unacknowledged_only: false,
        })
        .await
        .unwrap()
        .into_inner()
        .artifacts;
    assert_eq!(listed1.len(), 2);
    let crash_artifact = listed1
        .iter()
        .find(|item| item.kind == i32::from(crate::proto::ArtifactKind::Crash))
        .expect("crash artifact must be stored");
    assert_eq!(crash_artifact.sha256, planted_sha256);
    assert_eq!(crash_artifact.size_bytes, i64::try_from(planted_bytes.len()).unwrap());
    let corpus_artifact = listed1
        .iter()
        .find(|item| item.kind == i32::from(crate::proto::ArtifactKind::CorpusSummary))
        .expect("corpus summary artifact must be stored");
    let corpus_meta1: serde_json::Value =
        serde_json::from_str(&corpus_artifact.metadata_json).unwrap();
    assert_eq!(corpus_meta1["files"], 1);

    let (read_meta, read_bytes) = read_artifact_payload(&mut runs, &crash_artifact.public_id).await;
    assert_eq!(read_meta.public_id, crash_artifact.public_id);
    assert_eq!(read_bytes.as_slice(), planted_bytes);

    let control_runs = control
        .list_runs(crate::proto::ListRunsRequest {
            project_id: Some(project.id),
            before_id: None,
            limit: Some(10),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner()
        .runs;
    let control_first_run = control
        .get_run(crate::proto::GetRunRequest { run_id: control_runs[0].id })
        .await
        .unwrap()
        .into_inner();
    let mut log_stream = control
        .stream_job_logs(crate::proto::StreamJobLogsRequest {
            job_id: control_first_run.jobs[0].id,
            after_seq: None,
            follow: true,
        })
        .await
        .unwrap()
        .into_inner();
    let mut streamed_logs = Vec::new();
    while let Some(event) =
        tokio::time::timeout(std::time::Duration::from_secs(5), log_stream.message())
            .await
            .expect("follow=true log stream must terminate on crashed fuzz job")
            .unwrap()
    {
        if let Some(chunk) = event.chunk {
            streamed_logs.extend_from_slice(&chunk.data);
        }
    }
    let logs_text = String::from_utf8_lossy(&streamed_logs);
    assert!(logs_text.contains("thread panicked at planted crash"), "logs: {logs_text}");

    let corpus_check_script = temp.path().join("fuzz-reuse-corpus.sh");
    write_executable(
        &corpus_check_script,
        "#!/bin/sh\n\
         set -eu\n\
         CORPUS=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/corpus/$GARIMPO_TARGET\"\n\
         PREV=\"$(cat \"$CORPUS/seed-from-run1.bin\")\"\n\
         echo \"FOUND_PREVIOUS_CORPUS=$PREV\"\n\
         printf 'run2-corpus-entry' > \"$CORPUS/seed-from-run2.bin\"\n\
         echo '#2048\tDONE   cov: 55 ft: 99 corp: 2/34b exec/s: 1024 rss: 64Mb'\n\
         exit 0\n",
    );

    let (second_run, _) = trigger_fuzz_run(
        &mut runs,
        &project.public_id,
        &target.public_id,
        TEST_HEAD_SHA,
        serde_json::json!({
            "command": [corpus_check_script.to_string_lossy()],
            "duration_seconds": 15,
        }),
    )
    .await;
    let second_run_final =
        wait_for_run_terminal(&mut runs, &second_run.public_id, std::time::Duration::from_secs(20))
            .await;
    assert_eq!(
        second_run_final.run.as_ref().unwrap().state,
        i32::from(crate::proto::RunState::Succeeded)
    );
    assert_eq!(second_run_final.jobs[0].state, i32::from(crate::proto::JobState::Succeeded));
    let summary2: serde_json::Value =
        serde_json::from_str(&second_run_final.jobs[0].summary_json).unwrap();
    assert_eq!(summary2["corpus_files"], 2);
    assert_eq!(summary2["crash_count"], 0);

    let listed2 = runs
        .list_artifacts(crate::proto::ListArtifactsRequest {
            run_public_id: second_run.public_id.clone(),
            kind: Some(crate::proto::ArtifactKindChoice {
                kind: Some(crate::proto::artifact_kind_choice::Kind::CorpusSummary(())),
            }),
            unacknowledged_only: false,
        })
        .await
        .unwrap()
        .into_inner()
        .artifacts;
    assert_eq!(listed2.len(), 1);
    let corpus_meta2: serde_json::Value = serde_json::from_str(&listed2[0].metadata_json).unwrap();
    assert_eq!(corpus_meta2["files"], 2);

    std::fs::write(data_dir.join("projects/fuzzdemo/corpus/cbor_reader/third.bin"), b"new input")
        .unwrap();
    let rerun = control
        .rerun_run(crate::proto::RerunRunRequest {
            run_id: second_run.id,
            mode: i32::from(crate::proto::RerunRunMode::All),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(rerun.jobs[0].id, second_run_final.jobs[0].id);
    let retried =
        wait_for_run_terminal(&mut runs, &second_run.public_id, std::time::Duration::from_secs(20))
            .await;
    assert_eq!(retried.jobs[0].state, i32::from(crate::proto::JobState::Succeeded), "{retried:?}");
    let summary: serde_json::Value = serde_json::from_str(&retried.jobs[0].summary_json).unwrap();
    assert_eq!(summary["corpus_files"], 3);
    assert_eq!(retried.artifacts.len(), 2);
    assert_ne!(retried.artifacts[0].relative_path, retried.artifacts[1].relative_path);

    shutdown.cancel();
    worker_task.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_fuzz_run_stops_container_gracefully_and_keeps_corpus() {
    let served = crate::testing::Served::start().await.unwrap();
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut projects = ProjectsClient::new(channel.clone());
    let mut runs = RunsClient::new(channel);

    let (project, target) = setup_fuzz_project(&mut projects).await;
    let temp = TempDir::new("cancel-corpus");
    let git_root = temp.path().join("git");
    std::fs::create_dir_all(&git_root).unwrap();
    let state_dir = temp.path().join("worker-state");
    let data_dir = temp.path().join("worker-data");
    let ready_file = temp.path().join("fuzz-ready");

    let long_script = temp.path().join("fuzz-graceful.sh");
    write_executable(
        &long_script,
        &format!(
            "#!/bin/sh\n\
             set -eu\n\
             CORPUS=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/corpus/$GARIMPO_TARGET\"\n\
             mkdir -p \"$CORPUS\"\n\
             printf 'before-cancel' > \"$CORPUS/before-cancel.bin\"\n\
             on_term() {{\n\
               printf 'flushed-on-term' > \"$CORPUS/flushed-on-term.bin\"\n\
               exit 0\n\
             }}\n\
             trap on_term TERM\n\
             touch '{}'\n\
             while true; do\n\
               sleep 0.05\n\
             done\n",
            ready_file.display(),
        ),
    );

    let (shutdown, worker_task) = start_worker(
        &mut control,
        &served.grpc_url,
        "fuzz-cancel-worker",
        &state_dir,
        &git_root,
        Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Local,
            data_dir: data_dir.clone(),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        std::time::Duration::from_secs(3),
    )
    .await;

    let (run, _) = trigger_fuzz_run(
        &mut runs,
        &project.public_id,
        &target.public_id,
        TEST_HEAD_SHA,
        serde_json::json!({
            "command": [long_script.to_string_lossy()],
            "duration_seconds": 60,
        }),
    )
    .await;

    wait_for_file(&ready_file, std::time::Duration::from_secs(15)).await;

    let cancelled = runs
        .cancel_run(crate::proto::RunsServiceCancelRunRequest {
            public_id: run.public_id.clone(),
            reason: Some(crate::proto::RunCancelReasonChoice {
                reason: Some(crate::proto::run_cancel_reason_choice::Reason::UserRequested(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(cancelled.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Cancelled));
    assert_eq!(cancelled.jobs[0].state, i32::from(crate::proto::JobState::Cancelled));

    let corpus_dir = data_dir.join("projects/fuzzdemo/corpus/cbor_reader");
    let flushed_file = corpus_dir.join("flushed-on-term.bin");
    wait_for_file(&flushed_file, std::time::Duration::from_secs(15)).await;
    assert_eq!(std::fs::read(corpus_dir.join("before-cancel.bin")).unwrap(), b"before-cancel");
    assert_eq!(std::fs::read(&flushed_file).unwrap(), b"flushed-on-term");

    shutdown.cancel();
    worker_task.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn worker_shutdown_stops_fuzz_gracefully_keeps_corpus_and_requeues_job() {
    let served = crate::testing::Served::start().await.unwrap();
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut projects = ProjectsClient::new(channel.clone());
    let mut runs = RunsClient::new(channel);

    let (project, target) = setup_fuzz_project(&mut projects).await;
    let temp = TempDir::new("shutdown-corpus");
    let git_root = temp.path().join("git");
    std::fs::create_dir_all(&git_root).unwrap();
    let state_dir = temp.path().join("worker-state");
    let data_dir = temp.path().join("worker-data");
    let ready_file = temp.path().join("shutdown-ready");

    let long_script = temp.path().join("fuzz-shutdown.sh");
    write_executable(
        &long_script,
        &format!(
            "#!/bin/sh\n\
             set -eu\n\
             CORPUS=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/corpus/$GARIMPO_TARGET\"\n\
             mkdir -p \"$CORPUS\"\n\
             on_term() {{\n\
               printf 'flushed-on-shutdown' > \"$CORPUS/flushed-on-shutdown.bin\"\n\
               exit 0\n\
             }}\n\
             trap on_term TERM\n\
             touch '{}'\n\
             while true; do\n\
               sleep 0.05\n\
             done\n",
            ready_file.display(),
        ),
    );

    let (shutdown, worker_task) = start_worker(
        &mut control,
        &served.grpc_url,
        "fuzz-shutdown-worker",
        &state_dir,
        &git_root,
        Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Local,
            data_dir: data_dir.clone(),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        std::time::Duration::from_secs(10),
    )
    .await;

    let (run, _) = trigger_fuzz_run(
        &mut runs,
        &project.public_id,
        &target.public_id,
        TEST_HEAD_SHA,
        serde_json::json!({
            "command": [long_script.to_string_lossy()],
            "duration_seconds": 60,
        }),
    )
    .await;

    wait_for_file(&ready_file, std::time::Duration::from_secs(15)).await;
    shutdown.cancel();
    worker_task.await.unwrap().unwrap();

    let corpus_dir = data_dir.join("projects/fuzzdemo/corpus/cbor_reader");
    assert_eq!(
        std::fs::read(corpus_dir.join("flushed-on-shutdown.bin")).unwrap(),
        b"flushed-on-shutdown"
    );

    let after = runs
        .get_run(crate::proto::RunsServiceGetRunRequest { public_id: run.public_id })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(after.jobs[0].state, i32::from(crate::proto::JobState::Queued));
}

#[tokio::test(flavor = "multi_thread")]
async fn capability_gating_ci_first_priority_and_ci_leasing_while_fuzz_runs() {
    let served = crate::testing::Served::start().await.unwrap();
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker_client = WorkerClient::new(channel.clone());
    let mut projects = ProjectsClient::new(channel.clone());
    let mut runs = RunsClient::new(channel);

    let (project, target) = setup_fuzz_project(&mut projects).await;
    let temp = TempDir::new("ci-first-and-concurrent");
    let git_root = temp.path().join("git");
    std::fs::create_dir_all(&git_root).unwrap();
    let head_sha = create_local_bare_repo(&git_root, "lorenzolfm", "fuzzdemo");

    let ready_file = temp.path().join("concurrent-fuzz-ready");
    let long_script = temp.path().join("fuzz-long.sh");
    write_executable(
        &long_script,
        &format!(
            "#!/bin/sh\n\
             set -eu\n\
             trap 'exit 0' TERM\n\
             touch '{}'\n\
             while true; do\n\
               sleep 0.05\n\
             done\n",
            ready_file.display(),
        ),
    );

    let (fuzz_run, _) = trigger_fuzz_run(
        &mut runs,
        &project.public_id,
        &target.public_id,
        &head_sha,
        serde_json::json!({
            "command": [long_script.to_string_lossy()],
            "duration_seconds": 60,
        }),
    )
    .await;

    let no_batch_state = temp.path().join("no-batch-worker-state");
    let (no_batch_shutdown, no_batch_task) = start_worker(
        &mut control,
        &served.grpc_url,
        "ci-only-worker",
        &no_batch_state,
        &git_root,
        None,
        std::time::Duration::from_secs(10),
    )
    .await;
    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    let workers = control
        .list_workers(crate::proto::ListWorkersRequest { limit: Some(10) })
        .await
        .unwrap()
        .into_inner()
        .workers;
    let ci_only = workers.iter().find(|w| w.name == "ci-only-worker").unwrap();
    assert!(!ci_only.capabilities.as_ref().unwrap().fuzz);
    let fuzz_still_queued = runs
        .get_run(crate::proto::RunsServiceGetRunRequest { public_id: fuzz_run.public_id.clone() })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(fuzz_still_queued.jobs[0].state, i32::from(crate::proto::JobState::Queued));
    assert_eq!(fuzz_still_queued.jobs[0].attempt, 0);
    no_batch_shutdown.cancel();
    no_batch_task.await.unwrap().unwrap();
    control
        .update_worker(crate::proto::UpdateWorkerRequest {
            worker_id: ci_only.id,
            paused: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();

    let priority_ci_run = control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                crate::proto::ManualTriggerInput {
                    base_sha: None,
                    inputs: std::collections::HashMap::new(),
                },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: head_sha.clone(),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![
                crate::proto::NewJobInput {
                    name: "ci-priority-1".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["homelab".to_owned()],
                    spec_json: "{}".to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                },
                crate::proto::NewJobInput {
                    name: "ci-priority-2".to_owned(),
                    kind: Some(crate::proto::JobKindInput {
                        kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                    }),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchInput {
                        arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                    }),
                    required_labels: vec!["homelab".to_owned()],
                    spec_json: "{}".to_owned(),
                    max_attempts: Some(1),
                    reuse_key: None,
                },
            ],
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(priority_ci_run.jobs.len(), 2);

    let priority_token = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: Some("priority-probe".to_owned()),
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let paired_probe = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: priority_token.token,
            name: "priority-probe".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 10_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: false,
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                fuzz: true,
                batch_lane: None,
            }),
            labels: Vec::new(),
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let probe_bearer = paired_probe.bearer_token;

    let mut probe = async || {
        let request = bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &probe_bearer,
        );
        tokio::time::timeout(std::time::Duration::from_secs(20), worker_client.lease_job(request))
            .await
            .expect("lease poll must skip busy rows")
            .unwrap()
            .into_inner()
            .assignment
    };
    let run_id = priority_ci_run.run.as_ref().unwrap().id;
    let mut db = served.look().await.unwrap();
    let lock = db.transaction().await.unwrap();
    lock.query_one("SELECT id FROM runs WHERE id = $1 FOR UPDATE", &[&run_id]).await.unwrap();
    assert!(probe().await.is_none(), "a busy CI run still takes priority over fuzz");
    lock.rollback().await.unwrap();

    let first_lease = probe().await.expect("CI job must lease ahead of older fuzz job");
    assert_eq!(first_lease.job.as_ref().unwrap().name, "ci-priority-1");

    let lock = db.transaction().await.unwrap();
    lock.query_one("SELECT id FROM jobs WHERE id = $1 FOR UPDATE", &[&priority_ci_run.jobs[1].id])
        .await
        .unwrap();
    let batch_at_ci_cap = probe()
        .await
        .expect("free batch slot must lease fuzz even when CI slots are full and CI is queued");
    let leased_fuzz_job = batch_at_ci_cap.job.as_ref().unwrap();
    assert_eq!(leased_fuzz_job.name, "fuzz:cbor_reader");
    lock.rollback().await.unwrap();
    assert!(probe().await.is_none(), "must not lease again once both CI and batch slots are full");

    worker_client
        .release_lease(bearer_request(
            crate::proto::ReleaseLeaseRequest {
                shed: false,
                job_id: leased_fuzz_job.id,
                lease_id: batch_at_ci_cap.lease_id,
                refund_attempt: false,
                require_build_slot: false,
                gate_release: None,
                disk_free_mib: None,
            },
            &probe_bearer,
        ))
        .await
        .unwrap();

    control
        .cancel_run(crate::proto::CancelRunRequest {
            run_id,
            reason: Some(crate::proto::cancel_run_request::Reason::UserRequested(())),
        })
        .await
        .unwrap();
    control
        .revoke_worker(crate::proto::RevokeWorkerRequest {
            worker_id: paired_probe.worker.unwrap().id,
        })
        .await
        .unwrap();

    let live_state = temp.path().join("live-worker-state");
    let live_data = temp.path().join("live-worker-data");
    let (live_shutdown, live_task) = start_worker(
        &mut control,
        &served.grpc_url,
        "fuzz-and-ci-worker",
        &live_state,
        &git_root,
        Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Local,
            data_dir: live_data,
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        std::time::Duration::from_secs(3),
    )
    .await;

    wait_for_file(&ready_file, std::time::Duration::from_secs(15)).await;

    let ci_during_fuzz = control
        .trigger_run(crate::proto::TriggerRunRequest {
            project_id: project.id,
            trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                crate::proto::ManualTriggerInput {
                    base_sha: None,
                    inputs: std::collections::HashMap::new(),
                },
            )),
            ref_name: "refs/heads/main".to_owned(),
            head_sha,
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::NewJobInput {
                name: "ci-while-fuzzing".to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                }),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchInput {
                    arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                }),
                required_labels: vec!["homelab".to_owned()],
                spec_json: "{}".to_owned(),
                max_attempts: Some(1),
                reuse_key: None,
            }],
        })
        .await
        .unwrap()
        .into_inner();
    let ci_run_id = ci_during_fuzz.run.unwrap().id;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let got = control
            .get_run(crate::proto::GetRunRequest { run_id: ci_run_id })
            .await
            .unwrap()
            .into_inner();
        let state = crate::proto::RunState::try_from(got.run.unwrap().state).unwrap();
        if state == crate::proto::RunState::Succeeded {
            break;
        }
        assert_ne!(state, crate::proto::RunState::Failed);
        assert!(
            tokio::time::Instant::now() < deadline,
            "CI job failed to lease and finish while fuzz job was running (state={state:?})"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let fuzz_still_running = runs
        .get_run(crate::proto::RunsServiceGetRunRequest { public_id: fuzz_run.public_id.clone() })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(fuzz_still_running.jobs[0].state, i32::from(crate::proto::JobState::Running));

    runs.cancel_run(crate::proto::RunsServiceCancelRunRequest {
        public_id: fuzz_run.public_id,
        reason: Some(crate::proto::RunCancelReasonChoice {
            reason: Some(crate::proto::run_cancel_reason_choice::Reason::UserRequested(())),
        }),
    })
    .await
    .unwrap();

    live_shutdown.cancel();
    live_task.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_artifact_and_complete_job_enforce_payload_idempotency_and_size_bounds() {
    let served = crate::testing::Served::start().await.unwrap();
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut worker_client = WorkerClient::new(channel.clone());
    let mut projects = ProjectsClient::new(channel.clone());
    let mut runs = RunsClient::new(channel);

    let (project, target) = setup_fuzz_project(&mut projects).await;
    let (_run, triggered_job) = trigger_fuzz_run(
        &mut runs,
        &project.public_id,
        &target.public_id,
        TEST_HEAD_SHA,
        serde_json::json!({
            "image": null,
            "binary": null,
            "duration_seconds": null,
            "seed_corpus_dir": null,
        }),
    )
    .await;
    let enriched_nulls: serde_json::Value = serde_json::from_str(&triggered_job.spec_json).unwrap();
    assert_eq!(enriched_nulls["image"], "ghcr.io/lorenzolfm/fuzzdemo:latest");
    assert_eq!(enriched_nulls["binary"], "/usr/local/bin/fuzz_cbor_reader");
    assert_eq!(enriched_nulls["duration_seconds"], 30);
    assert_eq!(enriched_nulls["seed_corpus_dir"], "/seeds/cbor_reader");

    let token = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: Some("bounds-probe".to_owned()),
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let paired = worker_client
        .pair(crate::proto::PairRequest {
            pairing_token: token.token,
            name: "bounds-probe".to_owned(),
            target: Some(crate::proto::WorkerTargetInput {
                target: Some(crate::proto::worker_target_input::Target::X8664Linux(())),
            }),
            hardware: Some(crate::proto::WorkerHardware {
                cpu_cores: 4,
                memory_mib: 8_192,
                disk_free_mib: 10_000,
            }),
            capabilities: Some(crate::proto::WorkerCapabilities {
                nix: false,
                nix_eval_jobs: false,
                podman: false,
                docker: false,
                fuzz: true,
                batch_lane: None,
            }),
            labels: Vec::new(),
            max_concurrency: 1,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: false,
        })
        .await
        .unwrap()
        .into_inner();
    let bearer = paired.bearer_token;

    let leased = worker_client
        .lease_job(bearer_request(
            crate::proto::LeaseJobRequest { lease_ttl: None, lane: None },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner()
        .assignment
        .unwrap();
    let job_id = leased.job.as_ref().unwrap().id;
    let lease_id = leased.lease_id;
    worker_client
        .renew_lease(bearer_request(
            crate::proto::RenewLeaseRequest {
                job_id,
                lease_id,
                lease_ttl: None,
                mark_running: true,
            },
            &bearer,
        ))
        .await
        .unwrap();

    let payload = b"crash-bytes".to_vec();
    let digest: [u8; 32] = sha2::Sha256::digest(&payload).into();
    let metadata = crate::proto::UploadJobArtifactMetadata {
        job_id,
        lease_id,
        kind: Some(crate::proto::ArtifactKindInput {
            kind: Some(crate::proto::artifact_kind_input::Kind::Crash(())),
        }),
        relative_path: "projects/fuzzdemo/crashes/r1/sample".to_owned(),
        size_bytes: u64::try_from(payload.len()).unwrap(),
        sha256: digest.to_vec(),
        metadata_json: "{}".to_owned(),
        has_payload: false,
    };

    let created = worker_client
        .upload_job_artifact(bearer_request(
            tokio_stream::iter(vec![crate::proto::UploadJobArtifactRequest {
                payload: Some(crate::proto::upload_job_artifact_request::Payload::Metadata(
                    metadata.clone(),
                )),
            }]),
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(matches!(
        created.outcome,
        Some(crate::proto::upload_job_artifact_response::Outcome::Created(()))
    ));

    let mut with_payload_meta = metadata.clone();
    with_payload_meta.has_payload = true;
    let mismatch_err = worker_client
        .upload_job_artifact(bearer_request(
            tokio_stream::iter(vec![
                crate::proto::UploadJobArtifactRequest {
                    payload: Some(crate::proto::upload_job_artifact_request::Payload::Metadata(
                        with_payload_meta,
                    )),
                },
                crate::proto::UploadJobArtifactRequest {
                    payload: Some(crate::proto::upload_job_artifact_request::Payload::Chunk(
                        payload.clone(),
                    )),
                },
            ]),
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(mismatch_err.code(), tonic::Code::AlreadyExists);

    let oversized_chunk_meta = crate::proto::UploadJobArtifactMetadata {
        relative_path: "projects/fuzzdemo/crashes/r1/oversized-chunk".to_owned(),
        size_bytes: 1,
        has_payload: true,
        ..metadata
    };
    let overflow_err = worker_client
        .upload_job_artifact(bearer_request(
            tokio_stream::iter(vec![
                crate::proto::UploadJobArtifactRequest {
                    payload: Some(crate::proto::upload_job_artifact_request::Payload::Metadata(
                        oversized_chunk_meta,
                    )),
                },
                crate::proto::UploadJobArtifactRequest {
                    payload: Some(crate::proto::upload_job_artifact_request::Payload::Chunk(
                        b"too-many-bytes".to_vec(),
                    )),
                },
            ]),
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(overflow_err.code(), tonic::Code::InvalidArgument);

    let huge_summary = format!("{{\"pad\":\"{}\"}}", "x".repeat(70_000));
    let summary_err = worker_client
        .complete_job(bearer_request(
            crate::proto::CompleteJobRequest {
                job_id,
                lease_id,
                outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                    crate::proto::JobSucceededInput { summary_markdown: None },
                )),
                stats: None,
                summary_json: Some(huge_summary),
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(summary_err.code(), tonic::Code::InvalidArgument);
}

async fn sentinel_findings(served: &crate::testing::Served) -> Vec<sentinel::finding::Finding> {
    let (database, closer) = database_runtime::Database::build(
        served.test_database.database_url(),
        crate::databases::COMMAND,
    );
    let config = sentinel::config::parse(
        r#"
[sentinel]
default_repo = "acme/ops"

[[test_probe]]
name = "tests"
project = "fuzzdemo"
consecutive_failures = 1
"#,
    )
    .unwrap();
    let tests = database::within(
        database::Budget::of(1),
        features::sentinel::signals::load(
            &database.pool(),
            Some(&config),
            features::sentinel::signals::Scope::All,
        ),
    )
    .await
    .unwrap();
    closer.close();
    assert_eq!(tests.failures, []);
    assert_eq!(tests.repos, [sentinel::config::Repo::parse("lorenzolfm/fuzzdemo").unwrap()]);
    tests.findings
}

#[tokio::test(flavor = "multi_thread")]
async fn fuzz_results_group_recurring_crashes_compare_previous_run_and_acknowledge() {
    let served = crate::testing::Served::start().await.unwrap();
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut projects = ProjectsClient::new(channel.clone());
    let mut runs = RunsClient::new(channel);

    let (project, target) = setup_fuzz_project(&mut projects).await;
    let temp = TempDir::new("fuzz-results-ui");
    let git_root = temp.path().join("git");
    std::fs::create_dir_all(&git_root).unwrap();
    let state_dir = temp.path().join("worker-state");
    let data_dir = temp.path().join("worker-data");

    let night_one_bytes: &[u8] = b"\xde\xadnight-one-crash";
    let night_one_hex = artifacts::layout::Sha256Hex::digest(night_one_bytes).as_str().to_owned();
    let night_one_file = temp.path().join("night-one.bin");
    std::fs::write(&night_one_file, night_one_bytes).unwrap();

    let night_two_bytes: &[u8] = b"\xbe\xefnight-two-crash";
    let night_two_hex = artifacts::layout::Sha256Hex::digest(night_two_bytes).as_str().to_owned();
    let night_two_file = temp.path().join("night-two.bin");
    std::fs::write(&night_two_file, night_two_bytes).unwrap();

    let script_one = temp.path().join("fuzz-night-1.sh");
    write_executable(
        &script_one,
        &format!(
            "#!/bin/sh\n\
             set -eu\n\
             CORPUS=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/corpus/$GARIMPO_TARGET\"\n\
             CRASHES=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/crashes/$GARIMPO_RUN_ID\"\n\
             mkdir -p \"$CORPUS\" \"$CRASHES\"\n\
             printf 'entry-one-17bytes' > \"$CORPUS/seed-1.bin\"\n\
             cp '{}' \"$CRASHES/cbor_reader-01234567-panic-{night_one_hex}\"\n\
             echo '#1000\tNEW    cov: 40 ft: 80 corp: 1/17b exec/s: 500 rss: 64Mb'\n\
             echo \"thread '<unnamed>' panicked at src/cbor.rs:42:9:\"\n\
             echo 'index out of bounds: the len is 4 but the index is 9'\n\
             echo 'stack backtrace:'\n\
             echo '   0: fuzzdemo::cbor::decode_header'\n\
             echo '             at ./src/cbor.rs:42:9'\n\
             echo '    #0 0x55a100001111 in fuzzdemo::cbor::decode_header src/cbor.rs:42'\n\
             exit 77\n",
            night_one_file.display(),
        ),
    );

    let script_two = temp.path().join("fuzz-night-2.sh");
    write_executable(
        &script_two,
        &format!(
            "#!/bin/sh\n\
             set -eu\n\
             CORPUS=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/corpus/$GARIMPO_TARGET\"\n\
             CRASHES=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/crashes/$GARIMPO_RUN_ID\"\n\
             mkdir -p \"$CORPUS\" \"$CRASHES\"\n\
             printf 'entry-two-23bytes-extra' > \"$CORPUS/seed-2.bin\"\n\
             cp '{}' \"$CRASHES/cbor_reader-01234567-panic-{night_two_hex}\"\n\
             echo '#2500\tNEW    cov: 55 ft: 110 corp: 2/40b exec/s: 625 rss: 72Mb'\n\
             echo \"thread '<unnamed>' panicked at src/cbor.rs:42:9:\"\n\
             echo 'index out of bounds: the len is 4 but the index is 9'\n\
             echo 'stack backtrace:'\n\
             echo '   0: fuzzdemo::cbor::decode_header'\n\
             echo '             at ./src/cbor.rs:42:9'\n\
             echo '    #0 0x7f8800009999 in fuzzdemo::cbor::decode_header src/cbor.rs:42'\n\
             exit 77\n",
            night_two_file.display(),
        ),
    );

    let (shutdown, worker_task) = start_worker(
        &mut control,
        &served.grpc_url,
        "fuzz-results-worker",
        &state_dir,
        &git_root,
        Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Local,
            data_dir: data_dir.clone(),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        std::time::Duration::from_secs(30),
    )
    .await;

    let (run_one, _) = trigger_fuzz_run(
        &mut runs,
        &project.public_id,
        &target.public_id,
        TEST_HEAD_SHA,
        serde_json::json!({ "command": [script_one.to_string_lossy()] }),
    )
    .await;
    let done_one =
        wait_for_run_terminal(&mut runs, &run_one.public_id, std::time::Duration::from_secs(30))
            .await;
    assert_eq!(done_one.jobs[0].state, i32::from(crate::proto::JobState::Crashed));

    let (run_two, _) = trigger_fuzz_run(
        &mut runs,
        &project.public_id,
        &target.public_id,
        TEST_HEAD_SHA,
        serde_json::json!({ "command": [script_two.to_string_lossy()] }),
    )
    .await;
    let done_two =
        wait_for_run_terminal(&mut runs, &run_two.public_id, std::time::Duration::from_secs(30))
            .await;
    assert_eq!(done_two.jobs[0].state, i32::from(crate::proto::JobState::Crashed));

    let summary_two = runs
        .get_run_fuzz_summary(crate::proto::GetRunFuzzSummaryRequest { run_id: run_two.id })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(summary_two.jobs.len(), 1);
    let job_two_summary = &summary_two.jobs[0];
    let metrics_two = job_two_summary.metrics.as_ref().unwrap();
    assert_eq!(metrics_two.crashes_found, 1);
    assert_eq!(metrics_two.executions, Some(2500));
    assert_eq!(metrics_two.coverage_edges, Some(55));
    assert_eq!(metrics_two.features, Some(110));
    assert_eq!(metrics_two.corpus_files, Some(2));
    assert_eq!(metrics_two.corpus_total_bytes, Some(40));

    let prev = job_two_summary.previous.as_ref().expect("previous run must be linked");
    assert_eq!(prev.run_id, run_one.id);
    let prev_metrics = prev.metrics.as_ref().unwrap();
    assert_eq!(prev_metrics.crashes_found, 1);
    assert_eq!(prev_metrics.executions, Some(1000));
    assert_eq!(prev_metrics.coverage_edges, Some(40));
    assert_eq!(prev_metrics.corpus_files, Some(1));
    assert_eq!(prev_metrics.corpus_total_bytes, Some(17));

    let project_fuzzing = runs
        .get_project_fuzzing(crate::proto::GetProjectFuzzingRequest {
            lookup: Some(crate::proto::get_project_fuzzing_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(project_fuzzing.targets.len(), 1);
    let target_last = project_fuzzing.targets[0].last_run.as_ref().unwrap();
    assert_eq!(target_last.run_id, run_two.id);
    assert_eq!(target_last.previous.as_ref().unwrap().run_id, run_one.id);
    assert_eq!(project_fuzzing.unacknowledged_crashes.len(), 1);
    assert_eq!(project_fuzzing.acknowledged_crashes.len(), 0);

    let grouped = &project_fuzzing.unacknowledged_crashes[0];
    assert_eq!(grouped.target_name, "cbor_reader");
    assert_eq!(grouped.kind, i32::from(crate::proto::CrashKind::Panic));
    assert_eq!(grouped.occurrence_count, 2);
    assert_eq!(grouped.latest_run_id, run_two.id);
    assert!(grouped.acknowledged_at.is_none());

    let report = runs
        .get_crash_report(crate::proto::GetCrashReportRequest {
            artifact_public_id: grouped.latest_artifact_public_id.clone(),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(report.target_name, "cbor_reader");
    assert_eq!(report.kind, i32::from(crate::proto::CrashKind::Panic));
    assert_eq!(report.commit_sha, TEST_HEAD_SHA);
    assert!(report.payload_preview.is_some());
    assert!(report.group_acknowledged_at.is_none());
    assert_eq!(report.occurrences.len(), 2);
    assert!(report.stack_lines.iter().any(|line| line.contains("decode_header")));
    assert!(report.reproducer_command.starts_with("cargo fuzz run 'cbor_reader' "));
    assert!(report.reproducer_command.contains(&report.filename));
    assert!(report.inline_reproducer_script.is_some());
    assert!(report.regression_test.starts_with("#[test]\nfn regression_cbor_reader_panic_"));

    let findings = sentinel_findings(&served).await;
    assert_eq!(findings.len(), 1);
    let sentinel::finding::Evidence::Test {
        signal: sentinel::finding::TestSignal::Crash { signature, reproducer, regression_test, .. },
        ..
    } = findings[0].evidence()
    else {
        panic!("expected a crash")
    };
    assert_eq!(signature, &grouped.signature);
    assert_eq!(reproducer, report.inline_reproducer_script.as_ref().unwrap());
    assert_eq!(regression_test, &report.regression_test);

    let (_, downloaded) =
        read_artifact_payload(&mut runs, &grouped.latest_artifact_public_id).await;
    assert_eq!(downloaded, night_two_bytes);

    runs.acknowledge_crash(crate::proto::AcknowledgeCrashRequest {
        artifact_public_id: grouped.latest_artifact_public_id.clone(),
        acknowledge_matching_signature: true,
    })
    .await
    .unwrap();

    let after_ack = runs
        .get_project_fuzzing(crate::proto::GetProjectFuzzingRequest {
            lookup: Some(crate::proto::get_project_fuzzing_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(sentinel_findings(&served).await.len(), 0);
    assert_eq!(after_ack.unacknowledged_crashes.len(), 0);
    assert_eq!(after_ack.acknowledged_crashes.len(), 1);
    assert_eq!(after_ack.acknowledged_crashes[0].occurrence_count, 2);
    assert!(after_ack.acknowledged_crashes[0].acknowledged_at.is_some());

    let report_after_ack = runs
        .get_crash_report(crate::proto::GetCrashReportRequest {
            artifact_public_id: grouped.latest_artifact_public_id.clone(),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(report_after_ack.group_acknowledged_at.is_some());
    assert!(report_after_ack.occurrences.iter().all(|occ| occ.acknowledged_at.is_some()));

    shutdown.cancel();
    worker_task.await.unwrap().unwrap();
}

async fn release_test_window(served: &crate::testing::Served, run_id: i64) {
    let changed = served
        .look()
        .await
        .unwrap()
        .execute(
            "UPDATE slots SET status = 'cancelled', updated_at = now()
         WHERE run_id = $1 AND status = 'active'",
            &[&run_id],
        )
        .await
        .unwrap();
    assert_eq!(changed, 1);
}

fn mutation_worker_arch() -> crate::proto::WorkerArchChoice {
    let arch = match garimpo_worker::HostInfo::detect().unwrap().arch() {
        "aarch64" => crate::proto::worker_arch_choice::Arch::Aarch64(()),
        "x86_64" => crate::proto::worker_arch_choice::Arch::X8664(()),
        other => panic!("unsupported worker architecture {other}"),
    };
    crate::proto::WorkerArchChoice { arch: Some(arch) }
}

async fn mutation_worker(
    control: &mut ControlClient,
    served: &crate::testing::Served,
) -> (
    TempDir,
    tokio_util::sync::CancellationToken,
    tokio::task::JoinHandle<Result<(), garimpo_worker::agent::Error>>,
) {
    let temp = TempDir::new("mutation-slots");
    let binary = temp.path().join("podman");
    write_executable(
        &binary,
        r#"#!/bin/sh
set -eu
root=$(dirname "$0")
case "$1" in
  run)
    printf '%s\n' "$*" > "$root/args"
    for arg in "$@"; do
      case "$arg" in GARIMPO_RUN_ID=*) id=${arg#*=} ;; esac
    done
    dir="$root/data/projects/fuzzdemo/reports/$id"
    mkdir -p "$dir/diff"
    if test -f "$root/full"; then
      cp "$root/full" "$dir/inventory.json"
    elif test -f "$root/partial"; then
      printf '%s\n' '-a+b' '+a-b' > "$dir/diff/add.diff"
    else
      head -c 2097152 /dev/zero | tr '\000' a > "$dir/diff/add.diff"
    fi
    cp "$root/inventory" "$dir/mutants.json"
    cp "$root/results" "$dir/outcomes.json"
    touch "$root/ready"
    ;;
  inspect)
    if test -f "$root/partial"; then echo 'running|0|false'; else echo 'exited|2|false'; fi
    ;;
  stop) touch "$root/stopped" ;;
esac
"#,
    );
    let (shutdown, mut task) = start_worker(
        control,
        &served.grpc_url,
        "mutants",
        &temp.path().join("state"),
        temp.path(),
        Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Podman { binary },
            data_dir: temp.path().join("data"),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        std::time::Duration::from_secs(6),
    )
    .await;
    tokio::select! {
        result = &mut task => panic!("mutation worker stopped during startup: {result:?}"),
        _ = super::ci_tests::wait_for_worker(control, "for mutation slots", |worker| {
            worker.name == "mutants"
        }) => {}
    }
    (temp, shutdown, task)
}

#[tokio::test(flavor = "multi_thread")]
async fn mutation_shards_keep_survivors_until_caught_or_removed() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut control = ControlClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let (project, _) = setup_fuzz_project(&mut projects).await;
    let config = include_str!("../../examples/elo-garimpo.toml")
        .replace("slug = \"elo\"", "slug = \"fuzzdemo\"")
        .replace("github.com/lorenzolfm/elo", "github.com/lorenzolfm/fuzzdemo");
    projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: project.slug.clone(),
            config_toml: config,
        })
        .await
        .unwrap();
    let (temp, shutdown, task) = mutation_worker(&mut control, &served).await;
    let mut schedules = crate::proto::schedules_service_client::SchedulesServiceClient::connect(
        served.grpc_url.clone(),
    )
    .await
    .unwrap();
    let (_, token) = super::schedules_tests::create_admin_session(&served).await;
    let mut runs = RunsClient::connect(served.grpc_url.clone()).await.unwrap();
    let schedule = schedules
        .create_schedule(bearer_request(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(crate::proto::BatchKindChoice {
                    kind: Some(crate::proto::batch_kind_choice::Kind::Mutation(())),
                }),
                capacity_unit: "mutants".to_owned(),
                days_of_week: Some(crate::proto::DaysOfWeek {
                    monday: true,
                    tuesday: true,
                    wednesday: true,
                    thursday: true,
                    friday: true,
                    saturday: true,
                    sunday: true,
                }),
                start_minute_of_day: 60,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3600,
                enabled: true,
                shard_count: Some(2),
            },
            &token,
        ))
        .await
        .unwrap()
        .into_inner();
    let mutant = |function: &str, line: u32| {
        serde_json::json!({
            "file":"src/lib.rs","replacement":"*", "function":function,
            "span":{"start":{"line":line,"column":2},"end":{"line":line,"column":3}}
        })
    };
    let mut slots = schedule.materialized_slots.into_iter();
    for (night, (function, line, summary, add_lines, expected)) in [
        ("add", 1, "MissedMutant", &[1][..], &["1:2 *"][..]),
        ("other", 2, "CaughtMutant", &[2], &["1:2 *"]),
        ("other", 3, "CaughtMutant", &[3], &["1:2 *"]),
        ("add", 4, "MissedMutant", &[4], &["4:2 *"]),
        ("add", 5, "Timeout", &[5], &["4:2 *"]),
        ("add", 6, "CaughtMutant", &[6], &[]),
        ("add", 7, "MissedMutant", &[7], &["7:2 *"]),
        ("add", 8, "MissedMutant", &[7, 8], &["7:2 *", "8:2 *"]),
        ("add", 8, "CaughtMutant", &[7, 8], &["7:2 *"]),
        ("other", 10, "CaughtMutant", &[], &[]),
    ]
    .into_iter()
    .enumerate()
    {
        let results = serde_json::json!({"outcomes":[{
            "scenario":{"Mutant":mutant(function, line)}, "summary":summary,
        }]});
        let mut all = vec![mutant("other", line)];
        all.extend(add_lines.iter().map(|&line| mutant("add", line)));
        std::fs::write(temp.path().join("full"), serde_json::to_vec(&all).unwrap()).unwrap();
        std::fs::write(temp.path().join("inventory"), "[{}]").unwrap();
        std::fs::write(temp.path().join("results"), results.to_string()).unwrap();
        let started = schedules
            .start_slot_now(bearer_request(
                crate::proto::StartSlotNowRequest { public_id: slots.next().unwrap().public_id },
                &token,
            ))
            .await
            .unwrap()
            .into_inner();
        let done = wait_for_run_terminal(
            &mut runs,
            &started.run.unwrap().public_id,
            std::time::Duration::from_secs(15),
        )
        .await;
        assert_eq!(done.jobs[0].state, i32::from(crate::proto::JobState::Succeeded), "{done:?}");
        let run = done.run.unwrap();
        assert_eq!(run.state, i32::from(crate::proto::RunState::Succeeded));
        release_test_window(&served, run.id).await;
        let findings = sentinel_findings(&served).await;
        assert_eq!(findings.len(), usize::from(!expected.is_empty()), "night {night}");
        if !expected.is_empty() {
            let sentinel::finding::Evidence::Test {
                signal: sentinel::finding::TestSignal::Mutants { function, survivors, .. },
                ..
            } = findings[0].evidence()
            else {
                panic!("expected survivors")
            };
            assert_eq!(function, "add");
            assert_eq!(survivors, expected);
        }
    }
    shutdown.cancel();
    task.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn mutation_slots_preserve_outcomes_and_compare_survivors_on_graceful_stop() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut control = ControlClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut runs = RunsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut schedules = crate::proto::schedules_service_client::SchedulesServiceClient::connect(
        served.grpc_url.clone(),
    )
    .await
    .unwrap();
    let (_, token) = super::schedules_tests::create_admin_session(&served).await;
    let (project, _) = setup_fuzz_project(&mut projects).await;
    let config = include_str!("../../examples/elo-garimpo.toml")
        .replace("slug = \"elo\"", "slug = \"fuzzdemo\"")
        .replace("github.com/lorenzolfm/elo", "github.com/lorenzolfm/fuzzdemo");
    let target = projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: project.slug.clone(),
            config_toml: config.clone(),
        })
        .await
        .unwrap()
        .into_inner()
        .targets
        .into_iter()
        .find(|target| target.name == "elo-mutants")
        .unwrap();
    let (temp, shutdown, task) = mutation_worker(&mut control, &served).await;
    let (db, _close) = database_runtime::Database::build_with_budgeting(
        served.test_database.database_url(),
        crate::databases::COMMAND,
        database::Budgeting::WhenScoped,
    );
    let mut previous = None;
    for partial in [false, true] {
        let mut outcomes = Vec::new();
        for (index, summary) in
            ["MissedMutant", "CaughtMutant", "Timeout", "Unviable"].iter().enumerate()
        {
            let replacement = if partial && index == 0 { "-" } else { "*" };
            outcomes.push(serde_json::json!({
                "scenario": {"Mutant": {"file":"src/lib.rs","replacement":replacement,
                    "function": "add",
                    "span":{"start":{"line":1,"column":2},"end":{"line":1,"column":3}}}},
                "summary":summary, "diff_path":"diff/add.diff",
            }));
        }
        let results = serde_json::json!({"outcomes":outcomes}).to_string();
        std::fs::write(temp.path().join("results"), &results).unwrap();
        let inventory = if partial { "[{},{},{},{},{}]" } else { "[{},{},{},{}]" };
        std::fs::write(temp.path().join("inventory"), inventory).unwrap();
        if partial {
            let (_, target) = config.split_once("[[mutation_targets]]").unwrap();
            let extra = target.replace("name = \"elo-mutants\"", "name = \"second\"");
            projects
                .sync_project_config(crate::proto::SyncProjectConfigRequest {
                    slug: project.slug.clone(),
                    config_toml: format!("{config}\n[[mutation_targets]]{extra}"),
                })
                .await
                .unwrap();
            std::fs::write(temp.path().join("partial"), "").unwrap();
            std::fs::remove_file(temp.path().join("ready")).unwrap();
        }
        let now: i64 = served
            .look()
            .await
            .unwrap()
            .query_one("SELECT extract(epoch FROM now())::bigint", &[])
            .await
            .unwrap()
            .get(0);
        let slot = schedules
            .book_slot(bearer_request(
                crate::proto::BookSlotRequest {
                    project_public_id: project.public_id.clone(),
                    kind: Some(crate::proto::BatchKindChoice {
                        kind: Some(crate::proto::batch_kind_choice::Kind::Mutation(())),
                    }),
                    capacity_unit: "mutants".to_owned(),
                    starts_at: Some(prost_types::Timestamp { seconds: now + 3600, nanos: 0 }),
                    ends_at: Some(prost_types::Timestamp { seconds: now + 7200, nanos: 0 }),
                },
                &token,
            ))
            .await
            .unwrap()
            .into_inner()
            .slot
            .unwrap();
        let started = schedules
            .start_slot_now(bearer_request(
                crate::proto::StartSlotNowRequest { public_id: slot.public_id },
                &token,
            ))
            .await
            .unwrap()
            .into_inner();
        let run = started.run.unwrap();
        let job_id = started.jobs[0].id;
        if partial {
            wait_for_file(&temp.path().join("ready"), std::time::Duration::from_secs(10)).await;
            let run_id = database::types::RunId::try_from(run.id).unwrap();
            let stopped = db
                .pool()
                .write(async move |connection| {
                    database::queries::schedules::request_graceful_stop_for_run(
                        connection,
                        run_id,
                        std::time::Duration::from_secs(30),
                    )
                    .await
                })
                .await
                .unwrap();
            assert_eq!(stopped.moved_to_stopping, 1);
            assert_eq!(stopped.cancelled, 1);
        }
        let done =
            wait_for_run_terminal(&mut runs, &run.public_id, std::time::Duration::from_secs(15))
                .await;
        let expected = if partial {
            crate::proto::JobState::Incomplete
        } else {
            crate::proto::JobState::Succeeded
        };
        assert_eq!(done.jobs[0].state, i32::from(expected), "{done:?}");
        assert_eq!(done.run.unwrap().state, i32::from(crate::proto::RunState::Succeeded));
        if partial {
            assert_eq!(done.jobs[1].state, i32::from(crate::proto::JobState::Cancelled));
            let job = database::types::JobId::try_from(job_id).unwrap();
            let rerun = features::ci_runs::rerun_job(&db.pool(), job).await.unwrap();
            assert_eq!(rerun, database::queries::ci_runs::RerunJobOutcome::NotRerunnable);
        }
        let args = std::fs::read_to_string(temp.path().join("args")).unwrap();
        assert!(args.contains("--network=none"));
        assert!(args.contains("--tmpfs=/tmp:rw,exec,nosuid,nodev,mode=1777,size=2560m"));
        assert!(args.contains("CARGO_NET_OFFLINE=true"));
        let mutants = "elo-mutants:main cargo mutants --package elo";
        assert!(args.contains(&format!("{mutants} --jobs 1 -- --test-threads=2")), "{args}");
        let raw =
            done.artifacts.iter().find(|a| a.relative_path.ends_with("/outcomes.json")).unwrap();
        assert_eq!(read_artifact_payload(&mut runs, &raw.public_id).await.1, results.as_bytes());
        for scope in [
            crate::proto::list_mutation_jobs_request::Scope::ProjectId(project.id),
            crate::proto::list_mutation_jobs_request::Scope::RunId(run.id),
        ] {
            let run_scope =
                matches!(scope, crate::proto::list_mutation_jobs_request::Scope::RunId(_));
            let jobs = runs
                .list_mutation_jobs(crate::proto::ListMutationJobsRequest { scope: Some(scope) })
                .await
                .unwrap()
                .into_inner()
                .jobs;
            assert_eq!(jobs.len(), if partial && run_scope { 2 } else { 1 });
            assert_eq!(jobs[0].job_id, job_id);
        }
        let report = runs
            .get_mutation_report(crate::proto::GetMutationReportRequest { job_id, offset: 0 })
            .await
            .unwrap()
            .into_inner();
        assert_eq!((report.missed, report.caught, report.timeout, report.unviable), (1, 1, 1, 1));
        assert_eq!(report.total, Some(if partial { 5 } else { 4 }));
        assert_eq!(report.previous_run_id, previous);
        assert_eq!(report.survivors[0].newly_missed, partial);
        let findings = sentinel_findings(&served).await;
        assert_eq!(findings.len(), 1);
        let sentinel::finding::Evidence::Test {
            signal: sentinel::finding::TestSignal::Mutants { function, survivors, .. },
            ..
        } = findings[0].evidence()
        else {
            panic!("expected survivors")
        };
        assert_eq!(function, "add");
        assert_eq!(survivors, &["1:2 *"]);
        assert_eq!(report.survivors[0].diff.as_deref(), partial.then_some("-a+b\n+a-b\n"));
        assert_eq!(report.next_offset, None);
        assert_eq!(report.actionable_survivors, 1);
        assert_eq!(report.cosmetic_survivors, 0);
        assert_eq!(report.actionable_clusters.len(), 1);
        assert_eq!(report.actionable_clusters[0].file, "src/lib.rs");
        assert_eq!(report.actionable_clusters[0].function_name.as_deref(), Some("add"));
        assert_eq!(report.actionable_clusters[0].survivor_count, 1);
        assert!(report.actionable_clusters[0].exclusion.is_some());
        release_test_window(&served, run.id).await;
        previous = Some(run.id);
    }
    assert!(temp.path().join("stopped").exists());
    std::fs::remove_file(temp.path().join("partial")).unwrap();
    std::fs::write(temp.path().join("inventory"), "[{},{},{},{}]").unwrap();
    let manual_job = |name: &str, target_public_id: Option<String>| crate::proto::TriggerJobInput {
        name: name.to_owned(),
        kind: Some(crate::proto::JobKindChoice {
            kind: Some(crate::proto::job_kind_choice::Kind::Mutation(())),
        }),
        target_public_id,
        required_arch: Some(mutation_worker_arch()),
        spec_json: serde_json::json!({
            "image": "ghcr.io/lorenzolfm/elo-mutants:main",
        })
        .to_string(),
        ..Default::default()
    };
    let manual = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: project.public_id.clone(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::Manual(())),
            }),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: TEST_HEAD_SHA.to_owned(),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![
                manual_job("renamed", Some(target.public_id)),
                manual_job("mutation:elo-mutants", None),
            ],
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    let done = wait_for_run_terminal(
        &mut runs,
        &manual.run.unwrap().public_id,
        std::time::Duration::from_secs(15),
    )
    .await;
    assert_eq!(done.run.unwrap().state, i32::from(crate::proto::RunState::Succeeded));
    let latest = runs
        .list_mutation_jobs(crate::proto::ListMutationJobsRequest {
            scope: Some(crate::proto::list_mutation_jobs_request::Scope::ProjectId(project.id)),
        })
        .await
        .unwrap()
        .into_inner()
        .jobs;
    assert_eq!(latest.len(), 2);
    for job in manual.jobs {
        assert!(latest.iter().any(|latest| latest.job_id == job.id));
        let report = runs
            .get_mutation_report(crate::proto::GetMutationReportRequest {
                job_id: job.id,
                offset: 0,
            })
            .await
            .unwrap()
            .into_inner();
        assert_eq!(report.previous_run_id, if job.name == "renamed" { previous } else { None });
    }

    std::fs::write(temp.path().join("partial"), "").unwrap();
    std::fs::write(temp.path().join("inventory"), "[{},{},{},{},{}]").unwrap();
    drop(std::fs::remove_file(temp.path().join("ready")));
    drop(std::fs::remove_file(temp.path().join("stopped")));
    let before_stop = sentinel_findings(&served).await;
    assert_eq!(before_stop.len(), 1);
    let sharded_sched = schedules
        .create_schedule(bearer_request(
            crate::proto::CreateScheduleRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(crate::proto::BatchKindChoice {
                    kind: Some(crate::proto::batch_kind_choice::Kind::Mutation(())),
                }),
                capacity_unit: "mutants".to_owned(),
                days_of_week: Some(crate::proto::DaysOfWeek {
                    monday: true,
                    tuesday: true,
                    wednesday: true,
                    thursday: true,
                    friday: true,
                    saturday: true,
                    sunday: true,
                }),
                start_minute_of_day: 60,
                time_zone: "UTC".to_owned(),
                duration_seconds: 3600,
                enabled: true,
                shard_count: Some(7),
            },
            &token,
        ))
        .await
        .unwrap()
        .into_inner();
    let sched_public_id = sharded_sched.schedule.unwrap().public_id;
    let first_slot = sharded_sched.materialized_slots[0].public_id.clone();
    let sharded_started = schedules
        .start_slot_now(bearer_request(
            crate::proto::StartSlotNowRequest { public_id: first_slot },
            &token,
        ))
        .await
        .unwrap()
        .into_inner();
    let sharded_slot = sharded_started.slot.unwrap();
    assert_eq!(sharded_slot.shard_index, Some(0));
    assert_eq!(sharded_slot.shard_count, Some(7));
    let sharded_run = sharded_started.run.unwrap();
    let sharded_job_id = sharded_started.jobs[0].id;
    wait_for_file(&temp.path().join("ready"), std::time::Duration::from_secs(10)).await;
    let sharded_run_id = database::types::RunId::try_from(sharded_run.id).unwrap();
    let sharded_stopped = db
        .pool()
        .write(async move |connection| {
            database::queries::schedules::request_graceful_stop_for_run(
                connection,
                sharded_run_id,
                std::time::Duration::from_secs(30),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(sharded_stopped.moved_to_stopping, 1);
    let sharded_done = wait_for_run_terminal(
        &mut runs,
        &sharded_run.public_id,
        std::time::Duration::from_secs(15),
    )
    .await;
    assert_eq!(sharded_done.jobs[0].state, i32::from(crate::proto::JobState::Incomplete));
    assert_eq!(sentinel_findings(&served).await, before_stop);
    let sharded_args = std::fs::read_to_string(temp.path().join("args")).unwrap();
    let mutants = "elo-mutants:main cargo mutants --package elo";
    assert!(
        sharded_args.contains(&format!("{mutants} --shard 0/7 --jobs 1 -- --test-threads=2")),
        "{sharded_args}",
    );
    let sharded_listed = runs
        .list_mutation_jobs(crate::proto::ListMutationJobsRequest {
            scope: Some(crate::proto::list_mutation_jobs_request::Scope::RunId(sharded_run.id)),
        })
        .await
        .unwrap()
        .into_inner()
        .jobs;
    assert_eq!(sharded_listed[0].job_id, sharded_job_id);
    assert_eq!(sharded_listed[0].shard_index, Some(0));
    assert_eq!(sharded_listed[0].shard_count, Some(7));
    let sharded_report = runs
        .get_mutation_report(crate::proto::GetMutationReportRequest {
            job_id: sharded_job_id,
            offset: 0,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(sharded_report.previous_run_id, None);
    assert_eq!(sharded_report.survivors[0].diff.as_deref(), Some("-a+b\n+a-b\n"));
    let updated_sched = schedules
        .get_schedule(crate::proto::GetScheduleRequest { public_id: sched_public_id })
        .await
        .unwrap()
        .into_inner()
        .schedule
        .unwrap();
    assert_eq!(updated_sched.next_shard, Some(1));
    let updated_coverage = updated_sched.shard_coverage.unwrap();
    assert_eq!(updated_coverage.recent_slots_count, 1);
    assert_eq!(updated_coverage.covered_shards, vec![0]);

    shutdown.cancel();
    task.await.unwrap().unwrap();
}

async fn trigger_mutation_diff_pr(
    runs: &mut RunsClient,
    project_public_id: &str,
    base_sha: &str,
    pr_num: u32,
    head: &str,
) -> crate::proto::DomainRun {
    runs.trigger_run(crate::proto::RunsServiceTriggerRunRequest {
        project_public_id: project_public_id.to_owned(),
        trigger_event: Some(crate::proto::RunTriggerEventChoice {
            event: Some(crate::proto::run_trigger_event_choice::Event::PullRequest(())),
        }),
        ref_name: format!("refs/pull/{pr_num}/head"),
        head_sha: head.to_owned(),
        base_sha: Some(base_sha.to_owned()),
        pr_number: Some(pr_num),
        actor: "lorenzolfm".to_owned(),
        jobs: vec![crate::proto::TriggerJobInput {
            name: "nix-eval".to_owned(),
            kind: Some(crate::proto::JobKindChoice {
                kind: Some(crate::proto::job_kind_choice::Kind::NixEval(())),
            }),
            required_arch: Some(mutation_worker_arch()),
            required_labels: vec!["homelab".to_owned()],
            spec_json: "{}".to_owned(),
            ..Default::default()
        }],
    })
    .await
    .unwrap()
    .into_inner()
    .run
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn mutation_diff_runs_end_to_end_across_skip_advisory_blocking_and_timeout() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut control = ControlClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut runs = RunsClient::connect(served.grpc_url.clone()).await.unwrap();
    let (project, _) = setup_fuzz_project(&mut projects).await;

    let temp = TempDir::new("mutation-diff-e2e");
    let git_root = temp.path().join("git");
    let author = git_root.join("author");
    let bare = git_root.join("lorenzolfm").join("fuzzdemo.git");
    std::fs::create_dir_all(author.join("src")).unwrap();
    std::fs::create_dir_all(git_root.join("lorenzolfm")).unwrap();
    let run_git = |cwd: &std::path::Path, args: &[&str]| -> String {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    let make_garimpo_toml = |fail_on_survivor: bool, timeout_seconds: u32| {
        format!(
            r#"
[project]
slug = "fuzzdemo"
repo_url = "https://github.com/lorenzolfm/fuzzdemo"
default_branch = "main"

[[mutation_targets]]
name = "demo-mutants"
image = "ghcr.io/lorenzolfm/fuzzdemo-mutants:main"
tool = "cargo_mutants"
package = "fuzzdemo"
scope = ["--jobs", "1"]
default_duration_seconds = 600
default_overrun_policy = "allow_overrun"
cpu_millicores = 1000
memory_mib = 1024

[mutation_diff]
enabled = true
target = "demo-mutants"
timeout_seconds = {timeout_seconds}
fail_on_survivor = {fail_on_survivor}
"#
        )
    };
    run_git(&author, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(
        author.join("Cargo.toml"),
        "[package]\nname = \"fuzzdemo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(author.join("ci.toml"), "[nix]\nenabled = false\n").unwrap();
    std::fs::write(author.join("garimpo.toml"), make_garimpo_toml(false, 60)).unwrap();
    std::fs::write(author.join("README.md"), "base\n").unwrap();
    std::fs::write(author.join("src/lib.rs"), "pub fn add(a: i32, b: i32) -> i32 { a + b }\n")
        .unwrap();
    run_git(&author, &["add", "."]);
    run_git(&author, &["commit", "--quiet", "-m", "base"]);
    let base_sha = run_git(&author, &["rev-parse", "HEAD"]);

    std::fs::write(author.join("README.md"), "docs update\n").unwrap();
    run_git(&author, &["add", "README.md"]);
    run_git(&author, &["commit", "--quiet", "-m", "docs only"]);
    let docs_sha = run_git(&author, &["rev-parse", "HEAD"]);

    std::fs::write(
        author.join("src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 { a.saturating_add(b) }\n",
    )
    .unwrap();
    run_git(&author, &["add", "src/lib.rs"]);
    run_git(&author, &["commit", "--quiet", "-m", "rust advisory"]);
    let advisory_sha = run_git(&author, &["rev-parse", "HEAD"]);

    std::fs::write(author.join("garimpo.toml"), make_garimpo_toml(true, 60)).unwrap();
    run_git(&author, &["add", "garimpo.toml"]);
    run_git(&author, &["commit", "--quiet", "-m", "rust blocking"]);
    let blocking_sha = run_git(&author, &["rev-parse", "HEAD"]);

    run_git(
        &git_root,
        &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
    );
    run_git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);

    let nix_eval_stub = temp.path().join("nix-eval-jobs");
    write_executable(&nix_eval_stub, "#!/bin/sh\nexit 0\n");

    let podman = temp.path().join("podman");
    write_executable(
        &podman,
        r#"#!/bin/sh
set -eu
root=$(dirname "$0")
case "$1" in
  run)
    printf '%s\n' "$*" > "$root/args"
    touch "$root/podman_called"
    for arg in "$@"; do
      case "$arg" in GARIMPO_RUN_ID=*) id=${arg#*=} ;; esac
    done
    dir="$root/data/projects/fuzzdemo/reports/$id"
    test -s "$dir/changes.diff"
    test -f "$dir/src/src/lib.rs"
    cp "$dir/changes.diff" "$root/seen.diff"
    mkdir -p "$dir/diff"
    printf '%s\n' '-a.saturating_add(b)' '+0' > "$dir/diff/add.diff"
    cp "$root/inventory" "$dir/mutants.json"
    cp "$root/results" "$dir/outcomes.json"
    ;;
  inspect)
    if test -f "$root/hang"; then echo 'running|0|false'; else echo 'exited|2|false'; fi
    ;;
  stop)
    touch "$root/stopped"
    ;;
esac
"#,
    );

    let results = serde_json::json!({
        "outcomes": [
            {"scenario": "Baseline", "summary": "Success"},
            {
                "scenario": {
                    "Mutant": {
                        "package": "fuzzdemo",
                        "file": "src/lib.rs",
                        "function": "add",
                        "replacement": "0",
                        "span": {
                            "start": {"line": 1, "column": 37},
                            "end": {"line": 1, "column": 56}
                        }
                    }
                },
                "summary": "MissedMutant",
                "diff_path": "diff/add.diff"
            }
        ]
    })
    .to_string();
    std::fs::write(temp.path().join("results"), &results).unwrap();
    std::fs::write(temp.path().join("inventory"), "[{}]").unwrap();

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: Some("mut-diff-worker".to_owned()),
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let state_dir = temp.path().join("state");
    std::fs::create_dir_all(&state_dir).unwrap();
    let token_file = state_dir.join("pairing-token");
    std::fs::write(&token_file, format!("{}\n", pairing.token)).unwrap();
    let options = garimpo_worker::options::RunOptions {
        role: garimpo_worker::options::Role::Server(garimpo_worker::node::Config::default()),
        pause_file: None,
        server: served.grpc_url.clone(),
        name: "mut-diff-worker".to_owned(),
        state_dir,
        token_file: Some(token_file),
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::MIN,
        labels: Vec::new(),
        command: vec!["true".to_owned()],
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl: std::time::Duration::from_secs(6),
        job_timeout: std::time::Duration::from_secs(60),
        nix_binary: nix_eval_stub.to_string_lossy().into_owned(),
        nix_eval_jobs_binary: nix_eval_stub.to_string_lossy().into_owned(),
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        ci_slot_memory_mib: garimpo_worker::options::CI_SLOT_MEMORY_DEFAULT,
        batch: Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Podman { binary: podman },
            data_dir: temp.path().join("data"),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        gate: None,
        nix_daemon_cgroup: None,
        nix_daemon_observer: None,
        owner_active_cmd: None,
        nix_gc: None,
        budget: None,
    };
    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker_task = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        local_worker_env(),
        std::time::Duration::from_millis(50),
        shutdown.clone(),
    ));
    let (db, _close) = database_runtime::Database::build_with_budgeting(
        served.test_database.database_url(),
        crate::databases::COMMAND,
        database::Budgeting::WhenScoped,
    );

    let docs_run =
        trigger_mutation_diff_pr(&mut runs, &project.public_id, &base_sha, 10, &docs_sha).await;
    let docs_done =
        wait_for_run_terminal(&mut runs, &docs_run.public_id, std::time::Duration::from_secs(20))
            .await;
    assert_eq!(docs_done.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Succeeded));
    let docs_mut = docs_done.jobs.iter().find(|job| job.name == "mutation-diff").unwrap();
    assert_eq!(docs_mut.state, i32::from(crate::proto::JobState::Succeeded));
    assert!(!temp.path().join("podman_called").exists(), "non-Rust diff must not invoke podman");
    let docs_report = runs
        .get_mutation_report(crate::proto::GetMutationReportRequest {
            job_id: docs_mut.id,
            offset: 0,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!((docs_report.caught, docs_report.missed, docs_report.total), (0, 0, Some(0)));

    let adv_run =
        trigger_mutation_diff_pr(&mut runs, &project.public_id, &base_sha, 11, &advisory_sha).await;
    let adv_done =
        wait_for_run_terminal(&mut runs, &adv_run.public_id, std::time::Duration::from_secs(20))
            .await;
    assert_eq!(adv_done.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Succeeded));
    let adv_mut = adv_done.jobs.iter().find(|job| job.name == "mutation-diff").unwrap();
    assert_eq!(adv_mut.state, i32::from(crate::proto::JobState::Succeeded));
    assert!(temp.path().join("podman_called").exists());
    let args = std::fs::read_to_string(temp.path().join("args")).unwrap();
    assert!(args.contains("--in-diff /data/projects/fuzzdemo/reports/"), "{args}");
    let seen_diff = std::fs::read_to_string(temp.path().join("seen.diff")).unwrap();
    assert!(seen_diff.contains("saturating_add"), "{seen_diff}");
    let adv_report = runs
        .get_mutation_report(crate::proto::GetMutationReportRequest {
            job_id: adv_mut.id,
            offset: 0,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!((adv_report.caught, adv_report.missed, adv_report.total), (0, 1, Some(1)));
    assert_eq!(adv_report.survivors[0].file, "src/lib.rs");
    assert_eq!(adv_report.survivors[0].diff.as_deref(), Some("-a.saturating_add(b)\n+0\n"));
    let adv_job_id = database::types::JobId::try_from(adv_mut.id).unwrap();
    let adv_ctx = db
        .pool()
        .read(async move |conn| {
            database::queries::ci_runs::get_job_check_context(conn, adv_job_id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        features::github::conclusion_for_job(
            adv_ctx.project.mode,
            &adv_ctx.job,
            &adv_ctx.summary_json
        ),
        Some(features::github::CheckRunConclusion::Neutral),
    );
    let (_, adv_summary) =
        features::github::check_run_output_header("https://ci.example", &adv_ctx);
    assert!(adv_summary.contains("src/lib.rs:1:37"), "{adv_summary}");
    assert_eq!(sentinel_findings(&served).await.len(), 0);
    let project_mutations = runs
        .list_mutation_jobs(crate::proto::ListMutationJobsRequest {
            scope: Some(crate::proto::list_mutation_jobs_request::Scope::ProjectId(project.id)),
        })
        .await
        .unwrap()
        .into_inner()
        .jobs;
    assert!(project_mutations.is_empty(), "PR mutation-diff must not leak into project mutants");
    let run_mutations = runs
        .list_mutation_jobs(crate::proto::ListMutationJobsRequest {
            scope: Some(crate::proto::list_mutation_jobs_request::Scope::RunId(adv_run.id)),
        })
        .await
        .unwrap()
        .into_inner()
        .jobs;
    assert_eq!(run_mutations.len(), 1);
    assert_eq!(run_mutations[0].job_id, adv_mut.id);

    let blk_run =
        trigger_mutation_diff_pr(&mut runs, &project.public_id, &base_sha, 12, &blocking_sha).await;
    let blk_done =
        wait_for_run_terminal(&mut runs, &blk_run.public_id, std::time::Duration::from_secs(20))
            .await;
    assert_eq!(blk_done.run.as_ref().unwrap().state, i32::from(crate::proto::RunState::Failed));
    let blk_mut = blk_done.jobs.iter().find(|job| job.name == "mutation-diff").unwrap();
    assert_eq!(blk_mut.state, i32::from(crate::proto::JobState::Failed));
    let blk_report = runs
        .get_mutation_report(crate::proto::GetMutationReportRequest {
            job_id: blk_mut.id,
            offset: 0,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(blk_report.missed, 1);
    let blk_job_id = database::types::JobId::try_from(blk_mut.id).unwrap();
    let blk_ctx = db
        .pool()
        .read(async move |conn| {
            database::queries::ci_runs::get_job_check_context(conn, blk_job_id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        features::github::conclusion_for_job(
            blk_ctx.project.mode,
            &blk_ctx.job,
            &blk_ctx.summary_json
        ),
        Some(features::github::CheckRunConclusion::Failure),
    );

    std::fs::write(temp.path().join("hang"), "").unwrap();
    std::fs::write(temp.path().join("inventory"), "[{},{}]").unwrap();
    let timeout_run = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: project.public_id.clone(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::PullRequest(())),
            }),
            ref_name: "refs/pull/13/head".to_owned(),
            head_sha: advisory_sha.clone(),
            base_sha: Some(base_sha.clone()),
            pr_number: Some(13),
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::TriggerJobInput {
                name: "mutation-diff".to_owned(),
                kind: Some(crate::proto::JobKindChoice {
                    kind: Some(crate::proto::job_kind_choice::Kind::Mutation(())),
                }),
                required_arch: Some(mutation_worker_arch()),
                required_labels: vec!["homelab".to_owned()],
                spec_json: serde_json::json!({
                    "mode": "diff",
                    "target": "demo-mutants",
                    "image": "ghcr.io/lorenzolfm/fuzzdemo-mutants:main",
                    "package": "fuzzdemo",
                    "duration_seconds": 1,
                    "fail_on_survivor": false,
                    "base_sha": base_sha,
                })
                .to_string(),
                ..Default::default()
            }],
        })
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();
    let timeout_done = wait_for_run_terminal(
        &mut runs,
        &timeout_run.public_id,
        std::time::Duration::from_secs(20),
    )
    .await;
    assert_eq!(
        timeout_done.run.as_ref().unwrap().state,
        i32::from(crate::proto::RunState::Succeeded)
    );
    let timeout_mut = &timeout_done.jobs[0];
    assert_eq!(timeout_mut.state, i32::from(crate::proto::JobState::Incomplete));
    assert!(temp.path().join("stopped").exists(), "timeout must stop the container");
    let timeout_report = runs
        .get_mutation_report(crate::proto::GetMutationReportRequest {
            job_id: timeout_mut.id,
            offset: 0,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!((timeout_report.missed, timeout_report.total), (1, Some(2)));
    let timeout_job_id = database::types::JobId::try_from(timeout_mut.id).unwrap();
    let timeout_ctx = db
        .pool()
        .read(async move |conn| {
            database::queries::ci_runs::get_job_check_context(conn, timeout_job_id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        features::github::conclusion_for_job(
            timeout_ctx.project.mode,
            &timeout_ctx.job,
            &timeout_ctx.summary_json,
        ),
        Some(features::github::CheckRunConclusion::Neutral),
    );

    shutdown.cancel();
    worker_task.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn mutation_allow_overrun_outlasts_window_and_force_kill_preserves_partial_outcomes() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut control = ControlClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut runs = RunsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut schedules = crate::proto::schedules_service_client::SchedulesServiceClient::connect(
        served.grpc_url.clone(),
    )
    .await
    .unwrap();
    let (_, token) = super::schedules_tests::create_admin_session(&served).await;
    let (project, _) = setup_fuzz_project(&mut projects).await;
    let config = include_str!("../../garimpo.toml")
        .replace("slug = \"garimpo\"", "slug = \"fuzzdemo\"")
        .replace("github.com/lorenzolfm/garimpo", "github.com/lorenzolfm/fuzzdemo")
        .replace("idle_eligible = true", "idle_eligible = false");
    projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: project.slug.clone(),
            config_toml: config,
        })
        .await
        .unwrap();

    let temp = TempDir::new("mutation-overrun");
    let binary = temp.path().join("podman");
    write_executable(
        &binary,
        r#"#!/bin/sh
set -eu
root=$(dirname "$0")
case "$1" in
  run)
    printf '%s\n' "$*" > "$root/args"
    for arg in "$@"; do
      case "$arg" in GARIMPO_RUN_ID=*) id=${arg#*=} ;; esac
    done
    printf '%s' "$id" > "$root/current_run_id"
    dir="$root/data/projects/fuzzdemo/reports/$id"
    mkdir -p "$dir/diff"
    printf '%s\n' '-a + b' '+a - b' > "$dir/diff/add.diff"
    cp "$root/inventory" "$dir/mutants.json"
    if ! test -f "$root/flush_on_stop"; then
      cp "$root/results" "$dir/outcomes.json"
    fi
    touch "$root/ready"
    ;;
  inspect)
    if test -f "$root/keep_running"; then
      echo 'running|0|false'
    else
      echo 'exited|2|false'
    fi
    ;;
  stop)
    id=$(cat "$root/current_run_id")
    dir="$root/data/projects/fuzzdemo/reports/$id"
    cp "$root/results" "$dir/outcomes.json"
    touch "$root/stopped"
    ;;
esac
"#,
    );

    let full_results = serde_json::json!({
        "outcomes": [
            {"scenario": "Baseline", "summary": "Success"},
            {
                "scenario": {
                    "Mutant": {
                        "file": "src/lib.rs",
                        "function": "add",
                        "replacement": "-",
                        "span": {
                            "start": {"line": 1, "column": 2},
                            "end": {"line": 1, "column": 3}
                        }
                    }
                },
                "summary": "CaughtMutant"
            },
            {
                "scenario": {
                    "Mutant": {
                        "file": "src/lib.rs",
                        "function": "add",
                        "replacement": "*",
                        "span": {
                            "start": {"line": 1, "column": 2},
                            "end": {"line": 1, "column": 3}
                        }
                    }
                },
                "summary": "MissedMutant",
                "diff_path": "diff/add.diff"
            }
        ]
    })
    .to_string();
    std::fs::write(temp.path().join("results"), &full_results).unwrap();
    std::fs::write(temp.path().join("inventory"), "[{},{}]").unwrap();
    std::fs::write(temp.path().join("keep_running"), "").unwrap();

    let (shutdown, worker_task) = start_worker(
        &mut control,
        &served.grpc_url,
        "mut-overrun-worker",
        &temp.path().join("state"),
        temp.path(),
        Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Podman { binary },
            data_dir: temp.path().join("data"),
            max_cpu_millicores: std::num::NonZeroU32::new(8_000).unwrap(),
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        std::time::Duration::from_secs(3),
    )
    .await;
    let pair_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        assert!(!worker_task.is_finished(), "mut-overrun-worker exited before pairing");
        let workers = control
            .list_workers(crate::proto::ListWorkersRequest { limit: Some(10) })
            .await
            .unwrap()
            .into_inner()
            .workers;
        if workers.iter().any(|worker| worker.name == "mut-overrun-worker") {
            break;
        }
        assert!(
            tokio::time::Instant::now() < pair_deadline,
            "mut-overrun-worker did not pair in time"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let (db, _close) = database_runtime::Database::build_with_budgeting(
        served.test_database.database_url(),
        crate::databases::COMMAND,
        database::Budgeting::WhenScoped,
    );

    let now: i64 = served
        .look()
        .await
        .unwrap()
        .query_one("SELECT extract(epoch FROM now())::bigint", &[])
        .await
        .unwrap()
        .get(0);
    let slot = schedules
        .book_slot(bearer_request(
            crate::proto::BookSlotRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(crate::proto::BatchKindChoice {
                    kind: Some(crate::proto::batch_kind_choice::Kind::Mutation(())),
                }),
                capacity_unit: "mut-overrun-worker".to_owned(),
                starts_at: Some(prost_types::Timestamp { seconds: now + 3600, nanos: 0 }),
                ends_at: Some(prost_types::Timestamp { seconds: now + 3602, nanos: 0 }),
            },
            &token,
        ))
        .await
        .unwrap()
        .into_inner()
        .slot
        .unwrap();
    let started = schedules
        .start_slot_now(bearer_request(
            crate::proto::StartSlotNowRequest { public_id: slot.public_id },
            &token,
        ))
        .await
        .unwrap()
        .into_inner();
    let overrun_run = started.run.unwrap();
    let overrun_job = &started.jobs[0];

    wait_for_file(&temp.path().join("ready"), std::time::Duration::from_secs(10)).await;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;

    let tick_past_window = features::batch::tick_batch_scheduler(&db.pool()).await.unwrap();
    assert_eq!(tick_past_window.moved_to_stopping, 0);
    assert_eq!(tick_past_window.preempted, 0);
    assert_eq!(tick_past_window.slots_completed, 0);
    assert!(!temp.path().join("stopped").exists(), "allow_overrun must not stop at window end");

    let args = std::fs::read_to_string(temp.path().join("args")).unwrap();
    assert!(
        args.contains("--timeout=86430"),
        "allow_overrun mutation job should use safety cap, got: {args}"
    );

    std::fs::remove_file(temp.path().join("keep_running")).unwrap();
    let done = wait_for_run_terminal(
        &mut runs,
        &overrun_run.public_id,
        std::time::Duration::from_secs(15),
    )
    .await;
    assert_eq!(done.run.unwrap().state, i32::from(crate::proto::RunState::Succeeded));
    assert_eq!(done.jobs[0].state, i32::from(crate::proto::JobState::Succeeded));
    let full_report = runs
        .get_mutation_report(crate::proto::GetMutationReportRequest {
            job_id: overrun_job.id,
            offset: 0,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!((full_report.caught, full_report.missed, full_report.total), (1, 1, Some(2)));

    let tick_done = features::batch::tick_batch_scheduler(&db.pool()).await.unwrap();
    assert_eq!(tick_done.slots_completed, 1);
    assert_eq!(tick_done.idle_started, 0);

    let partial_results = serde_json::json!({
        "outcomes": [
            {"scenario": "Baseline", "summary": "Success"},
            {
                "scenario": {
                    "Mutant": {
                        "file": "src/lib.rs",
                        "function": "sub",
                        "replacement": "+",
                        "span": {
                            "start": {"line": 2, "column": 2},
                            "end": {"line": 2, "column": 3}
                        }
                    }
                },
                "summary": "CaughtMutant"
            },
            {
                "scenario": {
                    "Mutant": {
                        "file": "src/lib.rs",
                        "function": "sub",
                        "replacement": "/",
                        "span": {
                            "start": {"line": 2, "column": 2},
                            "end": {"line": 2, "column": 3}
                        }
                    }
                },
                "summary": "CaughtMutant"
            },
            {
                "scenario": {
                    "Mutant": {
                        "file": "src/lib.rs",
                        "function": "sub",
                        "replacement": "0",
                        "span": {
                            "start": {"line": 2, "column": 2},
                            "end": {"line": 2, "column": 3}
                        }
                    }
                },
                "summary": "MissedMutant",
                "diff_path": "diff/add.diff"
            }
        ]
    })
    .to_string();
    std::fs::write(temp.path().join("results"), &partial_results).unwrap();
    std::fs::write(temp.path().join("inventory"), "[{},{},{},{},{}]").unwrap();
    std::fs::write(temp.path().join("keep_running"), "").unwrap();
    std::fs::write(temp.path().join("flush_on_stop"), "").unwrap();
    std::fs::remove_file(temp.path().join("ready")).unwrap();

    let slot2 = schedules
        .book_slot(bearer_request(
            crate::proto::BookSlotRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(crate::proto::BatchKindChoice {
                    kind: Some(crate::proto::batch_kind_choice::Kind::Mutation(())),
                }),
                capacity_unit: "mut-overrun-worker".to_owned(),
                starts_at: Some(prost_types::Timestamp { seconds: now + 7200, nanos: 0 }),
                ends_at: Some(prost_types::Timestamp { seconds: now + 10800, nanos: 0 }),
            },
            &token,
        ))
        .await
        .unwrap()
        .into_inner()
        .slot
        .unwrap();
    let started2 = schedules
        .start_slot_now(bearer_request(
            crate::proto::StartSlotNowRequest { public_id: slot2.public_id },
            &token,
        ))
        .await
        .unwrap()
        .into_inner();
    let preempted_run = started2.run.unwrap();
    let preempted_job = &started2.jobs[0];

    wait_for_file(&temp.path().join("ready"), std::time::Duration::from_secs(10)).await;
    let preempted_run_id = database::types::RunId::try_from(preempted_run.id).unwrap();
    let killed = db
        .pool()
        .write(async move |connection| {
            database::queries::schedules::force_kill_run_for_slot(connection, preempted_run_id)
                .await
        })
        .await
        .unwrap();
    assert_eq!(killed.preempted_count, 1);

    wait_for_file(&temp.path().join("stopped"), std::time::Duration::from_secs(10)).await;

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    let partial_report = loop {
        match runs
            .get_mutation_report(crate::proto::GetMutationReportRequest {
                job_id: preempted_job.id,
                offset: 0,
            })
            .await
        {
            Ok(resp) => break resp.into_inner(),
            Err(_) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            },
            Err(error) => panic!("partial mutation report never recorded: {error}"),
        }
    };
    assert_eq!(
        (partial_report.caught, partial_report.missed, partial_report.total),
        (2, 1, Some(5))
    );
    assert_eq!(partial_report.survivors.len(), 1);
    assert_eq!(partial_report.survivors[0].diff.as_deref(), Some("-a + b\n+a - b\n"));

    let listed = runs
        .list_mutation_jobs(crate::proto::ListMutationJobsRequest {
            scope: Some(crate::proto::list_mutation_jobs_request::Scope::ProjectId(project.id)),
        })
        .await
        .unwrap()
        .into_inner()
        .jobs;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].job_id, preempted_job.id);
    assert_eq!(listed[0].run_id, preempted_run.id);
    assert_eq!(listed[0].state, i32::from(crate::proto::JobState::Preempted));

    shutdown.cancel();
    worker_task.await.unwrap().unwrap();
}

#[tokio::test]
async fn heavy_batch_job_blocks_ci_slots_until_it_ends_and_reports_via_heartbeat() {
    let served = crate::testing::Served::start().await.unwrap();
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut projects = ProjectsClient::new(channel.clone());
    let mut runs = RunsClient::new(channel);

    let temp = TempDir::new("slot-weight");
    let git_root = temp.path().join("git");
    std::fs::create_dir_all(&git_root).unwrap();
    let head_sha = create_local_bare_repo(&git_root, "lorenzolfm", "fuzzdemo");

    let upserted = projects
        .upsert_domain_project(crate::proto::UpsertDomainProjectRequest {
            slug: "fuzzdemo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "fuzzdemo".to_owned(),
            github_repo_id: 90_356,
            installation_id: 42,
            default_branch: "main".to_owned(),
            visibility: Some(crate::proto::ProjectVisibilityChoice {
                visibility: Some(crate::proto::project_visibility_choice::Visibility::Private(())),
            }),
            trust_policy: Some(crate::proto::TrustPolicyChoice {
                policy: Some(crate::proto::trust_policy_choice::Policy::AnyAuthor(())),
            }),
            default_labels: vec!["homelab".to_owned()],
            config_override_toml: None,
            enabled: true,
        })
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    let synced = projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: upserted.slug.clone(),
            config_toml: r#"
[project]
slug = "fuzzdemo"
repo_url = "https://github.com/lorenzolfm/fuzzdemo"
default_branch = "main"

[[mutation_targets]]
name = "garimpo-mutants"
image = "ghcr.io/lorenzolfm/fuzzdemo-mutants:main"
tool = "cargo_mutants"
default_duration_seconds = 60
default_overrun_policy = "kill_at_end"
cpu_millicores = 2000
memory_mib = 4096
ci_slot_weight = 3
"#
            .to_owned(),
        })
        .await
        .unwrap()
        .into_inner();
    let target = synced.targets.into_iter().next().unwrap();

    let batch_started = temp.path().join("batch-started");
    let batch_release = temp.path().join("batch-release");
    let batch_script = temp.path().join("heavy-batch.sh");
    write_executable(
        &batch_script,
        &format!(
            "#!/bin/sh\nset -eu\n\
             REPORTS=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/reports/$GARIMPO_RUN_ID\"\n\
             mkdir -p \"$REPORTS\"\n\
             : > {}\n\
             while [ ! -e {} ]; do sleep 0.05; done\n\
             printf '%s\\n' '{{\"outcomes\":[]}}' > \"$REPORTS/outcomes.json\"\n",
            batch_started.display(),
            batch_release.display(),
        ),
    );

    let pairing = control
        .create_pairing_token(crate::proto::CreatePairingTokenRequest {
            labels: vec!["homelab".to_owned()],
            ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
            machine_name: Some("slot-weight-worker".to_owned()),
            code_rule: Some(crate::proto::WorkerCodeRule {
                rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
            }),
        })
        .await
        .unwrap()
        .into_inner();
    let state_dir = temp.path().join("worker-state");
    std::fs::create_dir_all(&state_dir).unwrap();
    let token_file = state_dir.join("pairing-token");
    std::fs::write(&token_file, format!("{}\n", pairing.token)).unwrap();

    let options = garimpo_worker::options::RunOptions {
        role: garimpo_worker::options::Role::Server(garimpo_worker::node::Config::default()),
        pause_file: None,
        server: served.grpc_url.clone(),
        name: "slot-weight-worker".to_owned(),
        state_dir,
        token_file: Some(token_file),
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::new(4).unwrap(),
        labels: Vec::new(),
        command: vec!["true".to_owned()],
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl: std::time::Duration::from_secs(6),
        job_timeout: std::time::Duration::from_secs(60),
        nix_binary: "/nonexistent/garimpo-no-nix".to_owned(),
        nix_eval_jobs_binary: "/nonexistent/garimpo-no-nix-eval-jobs".to_owned(),
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        ci_slot_memory_mib: std::num::NonZeroU32::new(2_048).unwrap(),
        batch: Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Local,
            data_dir: temp.path().join("batch-data"),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        gate: None,
        nix_daemon_cgroup: None,
        nix_daemon_observer: None,
        owner_active_cmd: None,
        nix_gc: None,
        budget: None,
    };
    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker_task = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        local_worker_env(),
        std::time::Duration::from_millis(50),
        shutdown.clone(),
    ));

    let env = serde_json::json!({ "PATH": local_worker_env().path });
    let batch_run = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: upserted.public_id.clone(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::Manual(())),
            }),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: head_sha.clone(),
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::TriggerJobInput {
                name: "mutation:garimpo-mutants".to_owned(),
                kind: Some(crate::proto::JobKindChoice {
                    kind: Some(crate::proto::job_kind_choice::Kind::Mutation(())),
                }),
                target_public_id: Some(target.public_id.clone()),
                required_arch: Some(crate::proto::WorkerArchChoice {
                    arch: Some(crate::proto::worker_arch_choice::Arch::X8664(())),
                }),
                required_labels: vec!["homelab".to_owned()],
                spec_json: serde_json::json!({
                    "command": [batch_script.to_string_lossy()],
                    "env": env,
                    "duration_seconds": 30,
                })
                .to_string(),
                ..Default::default()
            }],
        })
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();

    let wait_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        if batch_started.exists() {
            let workers = control
                .list_workers(crate::proto::ListWorkersRequest { limit: Some(10) })
                .await
                .unwrap()
                .into_inner()
                .workers;
            if workers.iter().any(|worker| {
                worker.name == "slot-weight-worker"
                    && worker.blocked_ci_slots == 3
                    && worker.blocked_ci_slots_by.as_deref() == Some("mutation:garimpo-mutants")
            }) {
                break;
            }
        }
        assert!(
            tokio::time::Instant::now() < wait_deadline,
            "worker did not start batch job and report 3 blocked CI slots in time"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let during_dir = temp.path().join("during");
    std::fs::create_dir_all(&during_dir).unwrap();
    let during_jobs: Vec<crate::proto::TriggerJobInput> = (0..4)
        .map(|index| {
            let cmd = format!(
                "f=\"{}/active-{index}\"; : > \"$f\"; \
                 c=$(ls -1 \"{}\" | grep -c '^active-'); \
                 printf '%s\\n' \"$c\" > \"{}/obs-{index}\"; \
                 sleep 0.15; rm -f \"$f\"",
                during_dir.display(),
                during_dir.display(),
                during_dir.display(),
            );
            crate::proto::TriggerJobInput {
                name: format!("ci-during-{index}"),
                kind: Some(crate::proto::JobKindChoice {
                    kind: Some(crate::proto::job_kind_choice::Kind::Step(())),
                }),
                required_arch: Some(crate::proto::WorkerArchChoice {
                    arch: Some(crate::proto::worker_arch_choice::Arch::X8664(())),
                }),
                required_labels: vec!["homelab".to_owned()],
                spec_json: serde_json::json!({ "command": ["sh", "-c", cmd] }).to_string(),
                ..Default::default()
            }
        })
        .collect();
    let during_run = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: upserted.public_id.clone(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::Manual(())),
            }),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: head_sha.clone(),
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            jobs: during_jobs,
        })
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();
    let during_done =
        wait_for_run_terminal(&mut runs, &during_run.public_id, std::time::Duration::from_secs(20))
            .await;
    assert_eq!(
        during_done.run.as_ref().unwrap().state,
        i32::from(crate::proto::RunState::Succeeded)
    );
    for index in 0..4 {
        let observed: u32 = std::fs::read_to_string(during_dir.join(format!("obs-{index}")))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_eq!(
            observed, 1,
            "with max_concurrency=4 and batch weight 3, at most 1 CI job may run at once"
        );
    }

    std::fs::write(&batch_release, b"done\n").unwrap();
    let batch_done =
        wait_for_run_terminal(&mut runs, &batch_run.public_id, std::time::Duration::from_secs(20))
            .await;
    assert_eq!(
        batch_done.run.as_ref().unwrap().state,
        i32::from(crate::proto::RunState::Succeeded)
    );

    let clear_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let workers = control
            .list_workers(crate::proto::ListWorkersRequest { limit: Some(10) })
            .await
            .unwrap()
            .into_inner()
            .workers;
        if workers.iter().any(|worker| {
            worker.name == "slot-weight-worker"
                && worker.blocked_ci_slots == 0
                && worker.blocked_ci_slots_by.is_none()
        }) {
            break;
        }
        assert!(
            tokio::time::Instant::now() < clear_deadline,
            "worker did not clear blocked CI slots after batch job finished"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let after_dir = temp.path().join("after");
    std::fs::create_dir_all(&after_dir).unwrap();
    let after_jobs: Vec<crate::proto::TriggerJobInput> = (0..4)
        .map(|index| {
            let cmd = format!(
                ": > \"{}/ready-{index}\"; \
                 while [ $(ls -1 \"{}\" | grep -c '^ready-') -lt 4 ]; do sleep 0.05; done",
                after_dir.display(),
                after_dir.display(),
            );
            crate::proto::TriggerJobInput {
                name: format!("ci-after-{index}"),
                kind: Some(crate::proto::JobKindChoice {
                    kind: Some(crate::proto::job_kind_choice::Kind::Step(())),
                }),
                required_arch: Some(crate::proto::WorkerArchChoice {
                    arch: Some(crate::proto::worker_arch_choice::Arch::X8664(())),
                }),
                required_labels: vec!["homelab".to_owned()],
                spec_json: serde_json::json!({ "command": ["sh", "-c", cmd] }).to_string(),
                ..Default::default()
            }
        })
        .collect();
    let after_run = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: upserted.public_id.clone(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::Manual(())),
            }),
            ref_name: "refs/heads/main".to_owned(),
            head_sha,
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            jobs: after_jobs,
        })
        .await
        .unwrap()
        .into_inner()
        .run
        .unwrap();
    let after_done =
        wait_for_run_terminal(&mut runs, &after_run.public_id, std::time::Duration::from_secs(20))
            .await;
    assert_eq!(
        after_done.run.as_ref().unwrap().state,
        i32::from(crate::proto::RunState::Succeeded)
    );

    shutdown.cancel();
    worker_task.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn get_project_fuzz_summary_matches_get_project_fuzzing_across_crash_states() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut runs = RunsClient::connect(served.grpc_url.clone()).await.unwrap();
    let (project, target) = setup_fuzz_project(&mut projects).await;

    let pool = database::testing::pool(
        served.test_database.url(),
        std::num::NonZeroU16::new(2).unwrap(),
        database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
    )
    .unwrap();

    let missing_lookup = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest { lookup: None })
        .await
        .unwrap_err();
    assert_eq!(missing_lookup.code(), tonic::Code::InvalidArgument);

    let invalid_slug = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::Slug(
                "BAD SLUG".to_owned(),
            )),
        })
        .await
        .unwrap_err();
    assert_eq!(invalid_slug.code(), tonic::Code::InvalidArgument);

    let invalid_public_id = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::PublicId(
                "not-a-uuid".to_owned(),
            )),
        })
        .await
        .unwrap_err();
    assert_eq!(invalid_public_id.code(), tonic::Code::InvalidArgument);

    let not_found = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::Slug(
                "no-such-project".to_owned(),
            )),
        })
        .await
        .unwrap_err();
    assert_eq!(not_found.code(), tonic::Code::NotFound);

    let summary_zero_slug = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    let summary_zero_id = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::PublicId(
                project.public_id.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    let full_zero = runs
        .get_project_fuzzing(crate::proto::GetProjectFuzzingRequest {
            lookup: Some(crate::proto::get_project_fuzzing_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(summary_zero_slug.fuzz_target_count, 1);
    assert_eq!(summary_zero_slug.unacknowledged_crash_group_count, 0);
    assert_eq!(
        usize::try_from(summary_zero_slug.fuzz_target_count).unwrap(),
        full_zero.targets.len()
    );
    assert_eq!(
        usize::try_from(summary_zero_slug.unacknowledged_crash_group_count).unwrap(),
        full_zero.unacknowledged_crashes.len()
    );
    assert_eq!(summary_zero_id.fuzz_target_count, summary_zero_slug.fuzz_target_count);
    assert_eq!(
        summary_zero_id.unacknowledged_crash_group_count,
        summary_zero_slug.unacknowledged_crash_group_count
    );

    let triggered = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: project.public_id.clone(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::Manual(())),
            }),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: TEST_HEAD_SHA.to_owned(),
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::TriggerJobInput {
                name: "fuzz:cbor_reader".to_owned(),
                kind: Some(crate::proto::JobKindChoice {
                    kind: Some(crate::proto::job_kind_choice::Kind::Fuzz(())),
                }),
                target_public_id: Some(target.public_id.clone()),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchChoice {
                    arch: Some(crate::proto::worker_arch_choice::Arch::X8664(())),
                }),
                required_labels: vec!["homelab".to_owned()],
                spec_json: serde_json::json!({ "target": "cbor_reader" }).to_string(),
                max_attempts: None,
            }],
        })
        .await
        .unwrap()
        .into_inner();
    let job_id = database::types::JobId::try_from(triggered.jobs[0].id).unwrap();

    let insert_crash = |pool: database::Pool, idx: u8, signature: &'static str| async move {
        pool.write(async move |connection| {
            let row = database::queries::runs::insert_job_artifact(
                connection,
                &database::queries::runs::NewJobArtifact {
                    job_id,
                    kind: database::types::ArtifactKind::Crash,
                    relative_path: format!("crashes/crash-{idx}.bin").parse().unwrap(),
                    size_bytes: database::types::NonNegativeBigint::try_from(4_i64).unwrap(),
                    sha256: database::types::Sha256Digest::from([idx; 32]),
                    metadata_json: serde_json::json!({
                        "filename": format!("cbor_reader-panic-{idx}.bin"),
                        "target": "cbor_reader",
                        "kind": "panic",
                        "signature": signature,
                    }),
                },
            )
            .await?;
            Ok(row.public_id.to_string())
        })
        .await
        .unwrap()
    };

    let sig_a_first = insert_crash(pool.clone(), 1, "cbor_reader-panic-sig-a").await;
    let summary_single = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    let full_single = runs
        .get_project_fuzzing(crate::proto::GetProjectFuzzingRequest {
            lookup: Some(crate::proto::get_project_fuzzing_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(summary_single.unacknowledged_crash_group_count, 1);
    assert_eq!(
        usize::try_from(summary_single.unacknowledged_crash_group_count).unwrap(),
        full_single.unacknowledged_crashes.len()
    );

    let sig_a_second = insert_crash(pool.clone(), 2, "cbor_reader-panic-sig-a").await;
    let other_sig_crash = insert_crash(pool.clone(), 3, "cbor_reader-panic-sig-b").await;

    let summary_dups = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    let full_dups = runs
        .get_project_fuzzing(crate::proto::GetProjectFuzzingRequest {
            lookup: Some(crate::proto::get_project_fuzzing_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(summary_dups.unacknowledged_crash_group_count, 2);
    assert_eq!(
        usize::try_from(summary_dups.unacknowledged_crash_group_count).unwrap(),
        full_dups.unacknowledged_crashes.len()
    );

    runs.acknowledge_crash(crate::proto::AcknowledgeCrashRequest {
        artifact_public_id: sig_a_first,
        acknowledge_matching_signature: false,
    })
    .await
    .unwrap();

    let summary_partial_ack = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    let full_partial_ack = runs
        .get_project_fuzzing(crate::proto::GetProjectFuzzingRequest {
            lookup: Some(crate::proto::get_project_fuzzing_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(summary_partial_ack.unacknowledged_crash_group_count, 2);
    assert_eq!(
        usize::try_from(summary_partial_ack.unacknowledged_crash_group_count).unwrap(),
        full_partial_ack.unacknowledged_crashes.len()
    );

    runs.acknowledge_crash(crate::proto::AcknowledgeCrashRequest {
        artifact_public_id: sig_a_second,
        acknowledge_matching_signature: true,
    })
    .await
    .unwrap();

    let summary_mixed = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    let full_mixed = runs
        .get_project_fuzzing(crate::proto::GetProjectFuzzingRequest {
            lookup: Some(crate::proto::get_project_fuzzing_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(summary_mixed.unacknowledged_crash_group_count, 1);
    assert_eq!(
        usize::try_from(summary_mixed.unacknowledged_crash_group_count).unwrap(),
        full_mixed.unacknowledged_crashes.len()
    );
    assert_eq!(full_mixed.acknowledged_crashes.len(), 1);

    runs.acknowledge_crash(crate::proto::AcknowledgeCrashRequest {
        artifact_public_id: other_sig_crash,
        acknowledge_matching_signature: true,
    })
    .await
    .unwrap();

    let summary_all_acked = runs
        .get_project_fuzz_summary(crate::proto::GetProjectFuzzSummaryRequest {
            lookup: Some(crate::proto::get_project_fuzz_summary_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    let full_all_acked = runs
        .get_project_fuzzing(crate::proto::GetProjectFuzzingRequest {
            lookup: Some(crate::proto::get_project_fuzzing_request::Lookup::Slug(
                project.slug.clone(),
            )),
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(summary_all_acked.unacknowledged_crash_group_count, 0);
    assert_eq!(
        usize::try_from(summary_all_acked.unacknowledged_crash_group_count).unwrap(),
        full_all_acked.unacknowledged_crashes.len()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn get_crash_report_total_occurrence_count_exceeds_occurrences_cap() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut runs = RunsClient::connect(served.grpc_url.clone()).await.unwrap();
    let (project, target) = setup_fuzz_project(&mut projects).await;

    let pool = database::testing::pool(
        served.test_database.url(),
        std::num::NonZeroU16::new(2).unwrap(),
        database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
    )
    .unwrap();

    let triggered = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: project.public_id.clone(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::Manual(())),
            }),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: TEST_HEAD_SHA.to_owned(),
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            jobs: vec![
                crate::proto::TriggerJobInput {
                    name: "fuzz:cbor_reader:1".to_owned(),
                    kind: Some(crate::proto::JobKindChoice {
                        kind: Some(crate::proto::job_kind_choice::Kind::Fuzz(())),
                    }),
                    target_public_id: Some(target.public_id.clone()),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchChoice {
                        arch: Some(crate::proto::worker_arch_choice::Arch::X8664(())),
                    }),
                    required_labels: vec!["homelab".to_owned()],
                    spec_json: serde_json::json!({ "target": "cbor_reader" }).to_string(),
                    max_attempts: None,
                },
                crate::proto::TriggerJobInput {
                    name: "fuzz:cbor_reader:2".to_owned(),
                    kind: Some(crate::proto::JobKindChoice {
                        kind: Some(crate::proto::job_kind_choice::Kind::Fuzz(())),
                    }),
                    target_public_id: Some(target.public_id.clone()),
                    depends_on: Vec::new(),
                    required_arch: Some(crate::proto::WorkerArchChoice {
                        arch: Some(crate::proto::worker_arch_choice::Arch::X8664(())),
                    }),
                    required_labels: vec!["homelab".to_owned()],
                    spec_json: serde_json::json!({ "target": "cbor_reader" }).to_string(),
                    max_attempts: None,
                },
            ],
        })
        .await
        .unwrap()
        .into_inner();
    let job_ids = [
        database::types::JobId::try_from(triggered.jobs[0].id).unwrap(),
        database::types::JobId::try_from(triggered.jobs[1].id).unwrap(),
    ];

    let total_inserted: u32 = 70;
    let first_artifact_id = pool
        .write(async move |connection| {
            let mut first = String::new();
            for index in 0..total_inserted {
                let job_id = job_ids[usize::from(index >= 35)];
                let digest_byte = u8::try_from(index).unwrap();
                let row = database::queries::runs::insert_job_artifact(
                    connection,
                    &database::queries::runs::NewJobArtifact {
                        job_id,
                        kind: database::types::ArtifactKind::Crash,
                        relative_path: format!("crashes/cap-{index}.bin").parse().unwrap(),
                        size_bytes: database::types::NonNegativeBigint::try_from(4_i64).unwrap(),
                        sha256: database::types::Sha256Digest::from([digest_byte; 32]),
                        metadata_json: serde_json::json!({
                            "filename": format!("cbor_reader-cap-{index}.bin"),
                            "target": "cbor_reader",
                            "kind": "panic",
                            "signature": "cbor_reader-panic-many",
                        }),
                    },
                )
                .await?;
                if index == 0 {
                    first = row.public_id.to_string();
                }
            }
            Ok(first)
        })
        .await
        .unwrap();

    let report = runs
        .get_crash_report(crate::proto::GetCrashReportRequest {
            artifact_public_id: first_artifact_id,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(report.occurrences.len(), features::fuzz::CRASH_OCCURRENCES_MAX);
    assert_eq!(report.total_occurrence_count, total_inserted);
}

#[tokio::test(flavor = "multi_thread")]
async fn worker_recovers_interrupted_merge_and_preserves_results_over_corpus_scan_limit() {
    let served = crate::testing::Served::start().await.unwrap();
    let channel = tonic::transport::Endpoint::from_shared(served.grpc_url.clone())
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut control = ControlClient::new(channel.clone());
    let mut projects = ProjectsClient::new(channel.clone());
    let mut runs = RunsClient::new(channel);

    let (project, target) = setup_fuzz_project(&mut projects).await;
    let temp = TempDir::new("over-limit-and-recovery");
    let git_root = temp.path().join("git");
    std::fs::create_dir_all(&git_root).unwrap();
    let state_dir = temp.path().join("worker-state");
    let data_dir = temp.path().join("worker-data");

    let corpus_root = data_dir.join("projects/fuzzdemo/corpus");
    let corpus_dir = corpus_root.join("cbor_reader");
    let interrupted_id = uuid::Uuid::new_v4().simple().to_string();
    let leftover_staging = corpus_root.join(format!(".merge-{interrupted_id}-cbor_reader"));
    let leftover_control = corpus_root.join(format!(".merge-{interrupted_id}-cbor_reader.control"));
    std::fs::create_dir_all(&corpus_dir).unwrap();
    std::fs::create_dir_all(&leftover_staging).unwrap();
    std::fs::write(leftover_staging.join("partial"), b"partial").unwrap();
    std::fs::write(&leftover_control, b"control").unwrap();

    for index in 0..=garimpo_worker::batch::DIR_ENTRIES_MAX {
        std::fs::write(corpus_dir.join(format!("s-{index:06}")), b"a").unwrap();
    }

    let planted_bytes: &[u8] = b"over-limit-crash";
    let planted_hex = artifacts::layout::Sha256Hex::digest(planted_bytes).as_str().to_owned();
    let planted_source = temp.path().join("crash.bin");
    std::fs::write(&planted_source, planted_bytes).unwrap();

    let fuzz_script = temp.path().join("fuzz-over-limit.sh");
    write_executable(
        &fuzz_script,
        &format!(
            "#!/bin/sh\n\
             set -eu\n\
             CRASHES=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/crashes/$GARIMPO_RUN_ID\"\n\
             mkdir -p \"$CRASHES\"\n\
             cp '{}' \"$CRASHES/cbor_reader-01234567-panic-{planted_hex}\"\n\
             echo '#8192\tDONE   cov: 4594 ft: 9200 corp: 100001/100Kb exec/s: 1024 rss: 96Mb'\n\
             echo 'thread panicked at over limit test'\n\
             exit 77\n",
            planted_source.display(),
        ),
    );

    let (shutdown, worker_task) = start_worker(
        &mut control,
        &served.grpc_url,
        "fuzz-over-limit-worker",
        &state_dir,
        &git_root,
        Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Local,
            data_dir: data_dir.clone(),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        std::time::Duration::from_secs(10),
    )
    .await;

    let required_arch = if cfg!(target_arch = "aarch64") {
        crate::proto::worker_arch_choice::Arch::Aarch64(())
    } else {
        crate::proto::worker_arch_choice::Arch::X8664(())
    };
    let mut spec_json = serde_json::json!({
        "command": [fuzz_script.to_string_lossy()],
        "duration_seconds": 15,
    });
    spec_json["env"]["PATH"] = serde_json::Value::String(local_worker_env().path);
    let triggered = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: project.public_id.clone(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::Manual(())),
            }),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: TEST_HEAD_SHA.to_owned(),
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::TriggerJobInput {
                name: "fuzz:cbor_reader".to_owned(),
                kind: Some(crate::proto::JobKindChoice {
                    kind: Some(crate::proto::job_kind_choice::Kind::Fuzz(())),
                }),
                target_public_id: Some(target.public_id.clone()),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchChoice { arch: Some(required_arch) }),
                required_labels: vec!["homelab".to_owned()],
                spec_json: spec_json.to_string(),
                max_attempts: Some(1),
            }],
        })
        .await
        .unwrap()
        .into_inner();
    let run = triggered.run.unwrap();

    let mut worker_task = worker_task;
    let wait_timeout = std::time::Duration::from_secs(30);
    let final_run = tokio::select! {
        res = wait_for_run_terminal(&mut runs, &run.public_id, wait_timeout) => res,
        ended = &mut worker_task => panic!("worker exited before run completed: {ended:?}"),
    };
    assert_eq!(final_run.jobs.len(), 1);
    let final_job = &final_run.jobs[0];
    assert_eq!(final_job.state, i32::from(crate::proto::JobState::Crashed));
    let summary: serde_json::Value = serde_json::from_str(&final_job.summary_json).unwrap();
    assert_eq!(summary["executions"], 8192);
    assert_eq!(summary["coverage_edges"], 4594);
    assert_eq!(summary["crash_count"], 1);
    assert_eq!(summary["corpus_files"], garimpo_worker::batch::DIR_ENTRIES_MAX);
    assert_eq!(summary["corpus_scan_truncated"], true);

    assert!(!leftover_staging.exists());
    assert!(!leftover_control.exists());

    let listed = runs
        .list_artifacts(crate::proto::ListArtifactsRequest {
            run_public_id: run.public_id.clone(),
            kind: None,
            unacknowledged_only: false,
        })
        .await
        .unwrap()
        .into_inner()
        .artifacts;
    let corpus_artifact = listed
        .iter()
        .find(|item| item.kind == i32::from(crate::proto::ArtifactKind::CorpusSummary))
        .expect("corpus summary artifact must be recorded even over scan limit");
    let corpus_meta: serde_json::Value =
        serde_json::from_str(&corpus_artifact.metadata_json).unwrap();
    assert_eq!(corpus_meta["corpus_scan_truncated"], true);

    shutdown.cancel();
    worker_task.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn oom_killed_mutation_names_memory_limit_and_keeps_missed_mutants() {
    let served = crate::testing::Served::start().await.unwrap();
    let mut control = ControlClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut projects = ProjectsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut runs = RunsClient::connect(served.grpc_url.clone()).await.unwrap();
    let mut schedules = crate::proto::schedules_service_client::SchedulesServiceClient::connect(
        served.grpc_url.clone(),
    )
    .await
    .unwrap();
    let (_, token) = super::schedules_tests::create_admin_session(&served).await;
    let (project, _) = setup_fuzz_project(&mut projects).await;
    let config = r#"
[project]
slug = "fuzzdemo"
repo_url = "https://github.com/lorenzolfm/fuzzdemo"
default_branch = "main"

[[mutation_targets]]
name = "garimpo-mutants"
image = "ghcr.io/lorenzolfm/garimpo-mutants:main"
tool = "cargo_mutants"
default_duration_seconds = 3600
default_overrun_policy = "allow_overrun"
cpu_millicores = 2000
memory_mib = 1536
"#;
    let target = projects
        .sync_project_config(crate::proto::SyncProjectConfigRequest {
            slug: project.slug.clone(),
            config_toml: config.to_owned(),
        })
        .await
        .unwrap()
        .into_inner()
        .targets
        .into_iter()
        .find(|target| target.name == "garimpo-mutants")
        .unwrap();

    let temp = TempDir::new("mutation-oom");
    let binary = temp.path().join("podman");
    write_executable(
        &binary,
        r#"#!/bin/sh
set -eu
root=$(dirname "$0")
case "$1" in
  run)
    for arg in "$@"; do
      case "$arg" in GARIMPO_RUN_ID=*) id=${arg#*=} ;; esac
    done
    dir="$root/data/projects/fuzzdemo/reports/$id"
    mkdir -p "$dir/diff"
    if test -f "$root/write_partial"; then
      printf '%s\n' '-a+b' '+a-b' > "$dir/diff/add.diff"
      cp "$root/inventory" "$dir/mutants.json"
      cp "$root/results" "$dir/outcomes.json"
    fi
    ;;
  inspect)
    echo 'exited|137|true'
    ;;
  logs)
    echo 'Found 5 mutants to test'
    ;;
esac
"#,
    );
    let (shutdown, task) = start_worker(
        &mut control,
        &served.grpc_url,
        "homelab-oom",
        &temp.path().join("state"),
        temp.path(),
        Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Podman { binary },
            data_dir: temp.path().join("data"),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        std::time::Duration::from_secs(6),
    )
    .await;

    let paired_deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if task.is_finished() {
            let result = task.await;
            panic!("worker exited before pairing: {result:?}");
        }
        let workers = control
            .list_workers(crate::proto::ListWorkersRequest { limit: Some(10) })
            .await
            .unwrap()
            .into_inner()
            .workers;
        if workers.iter().any(|worker| worker.name == "homelab-oom") {
            break;
        }
        assert!(tokio::time::Instant::now() < paired_deadline, "worker did not pair in time");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let outcomes = serde_json::json!({
        "outcomes": [
            {
                "scenario": {
                    "Mutant": {
                        "file": "sentinel/src/lib.rs",
                        "replacement": "false",
                        "function": "check",
                        "span": {
                            "start": { "line": 12, "column": 4 },
                            "end": { "line": 12, "column": 8 }
                        }
                    }
                },
                "summary": "MissedMutant",
                "diff_path": "diff/add.diff"
            },
            {
                "scenario": {
                    "Mutant": {
                        "file": "sentinel/src/lib.rs",
                        "replacement": "true",
                        "function": "other",
                        "span": {
                            "start": { "line": 20, "column": 4 },
                            "end": { "line": 20, "column": 8 }
                        }
                    }
                },
                "summary": "CaughtMutant"
            }
        ]
    })
    .to_string();
    std::fs::write(temp.path().join("results"), &outcomes).unwrap();
    std::fs::write(temp.path().join("inventory"), "[{},{},{},{},{}]").unwrap();
    std::fs::write(temp.path().join("write_partial"), "").unwrap();

    let now: i64 = served
        .look()
        .await
        .unwrap()
        .query_one("SELECT extract(epoch FROM now())::bigint", &[])
        .await
        .unwrap()
        .get(0);
    let slot_one = schedules
        .book_slot(bearer_request(
            crate::proto::BookSlotRequest {
                project_public_id: project.public_id.clone(),
                kind: Some(crate::proto::BatchKindChoice {
                    kind: Some(crate::proto::batch_kind_choice::Kind::Mutation(())),
                }),
                capacity_unit: "homelab-oom".to_owned(),
                starts_at: Some(prost_types::Timestamp { seconds: now + 3600, nanos: 0 }),
                ends_at: Some(prost_types::Timestamp { seconds: now + 7200, nanos: 0 }),
            },
            &token,
        ))
        .await
        .unwrap()
        .into_inner()
        .slot
        .unwrap();
    let started_one = schedules
        .start_slot_now(bearer_request(
            crate::proto::StartSlotNowRequest { public_id: slot_one.public_id },
            &token,
        ))
        .await
        .unwrap()
        .into_inner();
    let run_one = started_one.run.unwrap();
    let job_one_id = started_one.jobs[0].id;
    let done_one =
        wait_for_run_terminal(&mut runs, &run_one.public_id, std::time::Duration::from_secs(15))
            .await;
    let job_one = &done_one.jobs[0];
    assert_eq!(job_one.state, i32::from(crate::proto::JobState::Failed));
    let summary_one: String = served
        .look()
        .await
        .unwrap()
        .query_one("SELECT summary_markdown FROM jobs WHERE id = $1", &[&job_one_id])
        .await
        .unwrap()
        .get(0);
    assert!(summary_one.contains("1536 MiB"), "{summary_one}");
    assert!(summary_one.contains("2 / 5 tested"), "{summary_one}");
    assert!(!summary_one.contains("invalid batch spec"), "{summary_one}");
    let summary_one_json: serde_json::Value = serde_json::from_str(&job_one.summary_json).unwrap();
    assert_eq!(summary_one_json["tested"], 2);
    assert_eq!(summary_one_json["total"], 5);
    assert_eq!(summary_one_json["missed"], 1);

    for scope in [
        crate::proto::list_mutation_jobs_request::Scope::ProjectId(project.id),
        crate::proto::list_mutation_jobs_request::Scope::RunId(run_one.id),
    ] {
        let listed = runs
            .list_mutation_jobs(crate::proto::ListMutationJobsRequest { scope: Some(scope) })
            .await
            .unwrap()
            .into_inner()
            .jobs;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].job_id, job_one_id);
        assert_eq!(listed[0].state, i32::from(crate::proto::JobState::Failed));
    }
    let report = runs
        .get_mutation_report(crate::proto::GetMutationReportRequest {
            job_id: job_one_id,
            offset: 0,
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!((report.missed, report.caught, report.timeout, report.unviable), (1, 1, 0, 0));
    assert_eq!(report.total, Some(5));
    assert_eq!(report.survivors.len(), 1);
    assert_eq!(report.survivors[0].file, "sentinel/src/lib.rs");
    assert_eq!(report.survivors[0].diff.as_deref(), Some("-a+b\n+a-b\n"));

    std::fs::remove_file(temp.path().join("write_partial")).unwrap();
    let required_arch = if cfg!(target_arch = "aarch64") {
        crate::proto::worker_arch_choice::Arch::Aarch64(())
    } else {
        crate::proto::worker_arch_choice::Arch::X8664(())
    };
    let triggered_two = runs
        .trigger_run(crate::proto::RunsServiceTriggerRunRequest {
            project_public_id: project.public_id.clone(),
            trigger_event: Some(crate::proto::RunTriggerEventChoice {
                event: Some(crate::proto::run_trigger_event_choice::Event::Manual(())),
            }),
            ref_name: "refs/heads/main".to_owned(),
            head_sha: TEST_HEAD_SHA.to_owned(),
            base_sha: None,
            pr_number: None,
            actor: "lorenzolfm".to_owned(),
            jobs: vec![crate::proto::TriggerJobInput {
                name: "mutation:garimpo-mutants".to_owned(),
                kind: Some(crate::proto::JobKindChoice {
                    kind: Some(crate::proto::job_kind_choice::Kind::Mutation(())),
                }),
                target_public_id: Some(target.public_id.clone()),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchChoice { arch: Some(required_arch) }),
                required_labels: vec!["homelab".to_owned()],
                spec_json: "{}".to_owned(),
                max_attempts: Some(1),
            }],
        })
        .await
        .unwrap()
        .into_inner();
    let run_two = triggered_two.run.unwrap();
    let job_two_id = triggered_two.jobs[0].id;
    let done_two =
        wait_for_run_terminal(&mut runs, &run_two.public_id, std::time::Duration::from_secs(15))
            .await;
    let job_two = &done_two.jobs[0];
    assert_eq!(job_two.state, i32::from(crate::proto::JobState::Failed));
    let summary_two: String = served
        .look()
        .await
        .unwrap()
        .query_one("SELECT summary_markdown FROM jobs WHERE id = $1", &[&job_two_id])
        .await
        .unwrap()
        .get(0);
    assert!(summary_two.contains("1536 MiB"), "{summary_two}");
    assert!(summary_two.contains("0 / ? tested"), "{summary_two}");
    assert!(!summary_two.contains("invalid batch spec"), "{summary_two}");

    let project_jobs = runs
        .list_mutation_jobs(crate::proto::ListMutationJobsRequest {
            scope: Some(crate::proto::list_mutation_jobs_request::Scope::ProjectId(project.id)),
        })
        .await
        .unwrap()
        .into_inner()
        .jobs;
    assert_eq!(project_jobs.len(), 1);
    assert_eq!(project_jobs[0].job_id, job_one_id);

    shutdown.cancel();
    task.await.unwrap().unwrap();
}
