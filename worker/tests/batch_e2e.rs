use std::os::unix::fs::PermissionsExt as _;

fn temp_dir(label: &str) -> std::io::Result<std::path::PathBuf> {
    let dir =
        std::env::temp_dir().join(format!("garimpo-worker-e2e-{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[test]
fn cli_parses_run_batch_for_k8s_podman_and_local_backends() {
    let k8s = garimpo_worker::Command::parse([
        "run-batch",
        "--backend",
        "k8s",
        "--spec",
        "/tmp/spec.json",
        "--data-dir",
        "/data",
        "--namespace",
        "garimpo",
        "--node-name",
        "homelab-2",
        "--pvc-name",
        "garimpo-data",
        "--image-pull-secret",
        "ghcr-pull",
    ])
    .unwrap();
    assert_eq!(
        k8s,
        garimpo_worker::Command::RunBatch {
            backend: garimpo_worker::batch::BatchBackend::Kubernetes {
                namespace: "garimpo".to_owned(),
                node_name: "homelab-2".to_owned(),
                pvc_name: "garimpo-data".to_owned(),
                image_pull_secrets: vec!["ghcr-pull".to_owned()],
            },
            spec_path: std::path::PathBuf::from("/tmp/spec.json"),
            data_dir: std::path::PathBuf::from("/data"),
        }
    );

    let podman = garimpo_worker::Command::parse([
        "run-batch",
        "--backend",
        "podman",
        "--spec",
        "/tmp/spec.json",
        "--data-dir",
        "/var/lib/garimpo",
        "--podman-bin",
        "/usr/bin/podman",
    ])
    .unwrap();
    assert_eq!(
        podman,
        garimpo_worker::Command::RunBatch {
            backend: garimpo_worker::batch::BatchBackend::Podman {
                binary: std::path::PathBuf::from("/usr/bin/podman"),
            },
            spec_path: std::path::PathBuf::from("/tmp/spec.json"),
            data_dir: std::path::PathBuf::from("/var/lib/garimpo"),
        }
    );

    assert!(garimpo_worker::Command::parse(["run-batch"]).is_err());
    assert!(
        garimpo_worker::Command::parse([
            "run-batch",
            "--backend",
            "bogus",
            "--spec",
            "/tmp/s.json",
            "--data-dir",
            "/tmp/d",
        ])
        .is_err()
    );
}

#[test]
fn worker_runs_fuzz_target_end_to_end_and_stores_corpus_and_crash_artifacts() {
    let dir = temp_dir("fuzz-local").unwrap();
    let script_path = dir.join("fake-fuzzer.sh");
    let script = "\
#!/bin/sh
set -eu
CORPUS=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/corpus/$GARIMPO_TARGET\"
CRASHES=\"$GARIMPO_DATA_DIR/projects/$GARIMPO_PROJECT/crashes/$GARIMPO_RUN_ID\"
mkdir -p \"$CORPUS\" \"$CRASHES\"
printf 'seed-one' > \"$CORPUS/aa11\"
printf 'seed-two' > \"$CORPUS/bb22\"
printf 'boom-input' > \"$CRASHES/cbor_reader-deadbeef-panic-cc33\"
printf 'INFO: Seed: 12345\\n'
printf '#4096\\tDONE   cov: 128 ft: 256 corp: 2/16b lim: 4096 exec/s: 2048 rss: 32Mb\\n'
";
    std::fs::write(&script_path, script).unwrap();
    let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script_path, perms).unwrap();

    let mut env = std::collections::BTreeMap::new();
    #[expect(
        clippy::disallowed_methods,
        reason = "Nix build sandbox provides coreutils such as mkdir only on PATH"
    )]
    if let Ok(path) = std::env::var("PATH")
        && !path.is_empty()
    {
        env.insert("PATH".to_owned(), path);
    }

    let run_id = uuid::Uuid::new_v4();
    let spec = runner::RunSpec {
        run_id,
        project_slug: "elo".to_owned(),
        target_name: "cbor_reader".to_owned(),
        kind: runner::RunKind::Fuzz,
        image: "ghcr.io/lorenzolfm/elo-fuzz:main".to_owned(),
        command: vec![script_path.to_string_lossy().into_owned()],
        args: Vec::new(),
        env,
        commit_ref: "deadbeef".to_owned(),
        cpu_millicores: std::num::NonZeroU32::new(1_000).unwrap(),
        memory_mib: std::num::NonZeroU32::new(512).unwrap(),
        deadline_seconds: std::num::NonZeroU32::new(30).unwrap(),
        data_mount_path: "/data".to_owned(),
        seed_corpus_dir: None,
        dictionary: None,
    };
    let spec_path = dir.join("spec.json");
    std::fs::write(&spec_path, serde_json::to_vec(&spec).unwrap()).unwrap();
    let data_dir = dir.join("work-data");

    let command = garimpo_worker::Command::RunBatch {
        backend: garimpo_worker::batch::BatchBackend::Local,
        spec_path,
        data_dir,
    };
    let mut output = Vec::new();
    garimpo_worker::run(&command, &mut output).unwrap();
    let report: garimpo_worker::batch::BatchExecutionReport =
        serde_json::from_slice(&output).unwrap();

    assert_eq!(report.state, runner::JobState::Succeeded);
    assert_eq!(report.corpus_dir, "projects/elo/corpus/cbor_reader");
    assert_eq!(report.corpus_files, 2);
    assert_eq!(report.crashes.len(), 1);
    assert_eq!(
        report.crashes[0].relative_path,
        format!("projects/elo/crashes/{run_id}/cbor_reader-deadbeef-panic-cc33")
    );
    assert_eq!(report.crashes[0].size_bytes, 10);
    assert_eq!(report.crashes[0].sha256_hex.len(), 64);

    let libfuzzer = report.libfuzzer_report.unwrap();
    assert!(libfuzzer.completed);
    let stats = libfuzzer.stats.unwrap();
    assert_eq!(stats.coverage_edges, 128);
    assert_eq!(stats.features, 256);
    assert_eq!(stats.executions, 4096);

    drop(std::fs::remove_dir_all(&dir));
}

#[tokio::test]
async fn a_shutdown_ends_the_podman_probe() {
    let dir = temp_dir("podman-probe-shutdown").unwrap();
    let podman = dir.join("podman");
    std::fs::write(&podman, "#!/bin/sh\n: > \"$HOME/started\"\nexec sleep 600\n").unwrap();
    std::fs::set_permissions(&podman, std::fs::Permissions::from_mode(0o755)).unwrap();
    let state_dir = dir.join("state");
    let started = state_dir.join(garimpo_worker::agent::JOBS_DIR).join("started");
    let missing = dir.join("missing").to_string_lossy().into_owned();
    let options = garimpo_worker::options::RunOptions {
        server: "http://127.0.0.1:1".to_owned(),
        name: "podman-probe-shutdown".to_owned(),
        state_dir,
        token_file: None,
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::MIN,
        labels: Vec::new(),
        command: vec!["true".to_owned()],
        git_base_url: format!("file://{}", dir.display()),
        lease_ttl: std::time::Duration::from_secs(30),
        job_timeout: std::time::Duration::from_mins(1),
        nix_binary: missing.clone(),
        nix_eval_jobs_binary: missing,
        nix_cores: None,
        nix_max_jobs: None,
        cache_url: None,
        bind_interface: None,
        bind_address: None,
        caffeinate_per_job: None,
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        ci_slot_memory_mib: garimpo_worker::options::CI_SLOT_MEMORY_DEFAULT,
        batch: Some(garimpo_worker::options::BatchConfig {
            backend: garimpo_worker::batch::BatchBackend::Podman { binary: podman },
            data_dir: dir.join("data"),
            max_cpu_millicores: garimpo_worker::options::BATCH_MAX_CPU_MILLICORES_DEFAULT,
            max_memory_mib: garimpo_worker::options::BATCH_MAX_MEMORY_MIB_DEFAULT,
        }),
        gate: None,
        nix_gc: None,
        nix_daemon_cgroup: None,
        nix_daemon_observer: None,
        owner_active_cmd: None,
        budget: None,
        role: garimpo_worker::options::Role::Server(garimpo_worker::node::Config::default()),
        pause_file: None,
    };
    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal(),
        std::time::Duration::from_millis(50),
        garimpo_worker::agent::HEARTBEAT_EVERY,
        None,
        shutdown.clone(),
    ));
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while !started.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the worker must probe Podman");

    shutdown.cancel();
    let served = tokio::time::timeout(std::time::Duration::from_secs(5), worker)
        .await
        .expect("a shutdown must not wait for the probe's timeout")
        .unwrap();
    assert!(served.is_ok(), "a shutdown during the probe is not an error: {served:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}
