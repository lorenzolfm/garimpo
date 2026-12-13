use runner::Runner as _;
use std::os::unix::fs::PermissionsExt as _;

const fn nz(value: u32) -> std::num::NonZeroU32 {
    match std::num::NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

fn temp_dir(label: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("garimpo-podman-{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn write_fake_podman(dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let script_path = dir.join("fake-podman.sh");
    let state_dir = dir.join("state");
    std::fs::create_dir_all(&state_dir)?;
    let script = format!(
        "#!/bin/sh\n\
         set -eu\n\
         STATE_DIR=\"{}\"\n\
         cmd=\"$1\"\n\
         shift\n\
         case \"$cmd\" in\n\
           ps)\n\
             for f in \"$STATE_DIR\"/*.running; do\n\
               [ -e \"$f\" ] || continue\n\
               basename \"$f\" .running\n\
             done\n\
             ;;\n\
           run)\n\
             name=\"\"\n\
             has_net_none=0\n\
             prev=\"\"\n\
             for arg in \"$@\"; do\n\
               if [ \"$prev\" = \"--name\" ]; then name=\"$arg\"; fi\n\
               if [ \"$arg\" = \"--network=none\" ]; then has_net_none=1; fi\n\
               prev=\"$arg\"\n\
             done\n\
             if [ \"$has_net_none\" -ne 1 ]; then\n\
               echo \"missing --network=none\" >&2\n\
               exit 1\n\
             fi\n\
             if [ -e \"$STATE_DIR/$name.state\" ]; then\n\
               echo \"container name already in use\" >&2\n\
               exit 125\n\
             fi\n\
             printf '%s\\n' \"$@\" > \"$STATE_DIR/$name.args\"\n\
             printf 'exited|0|false\\n' > \"$STATE_DIR/$name.state\"\n\
             printf 'fuzz done cov: 42\\n' > \"$STATE_DIR/$name.log\"\n\
             echo \"$name\"\n\
             ;;\n\
           inspect)\n\
             name=\"\"\n\
             for arg in \"$@\"; do name=\"$arg\"; done\n\
             if [ ! -e \"$STATE_DIR/$name.state\" ]; then\n\
               echo \"no such container: $name\" >&2\n\
               exit 125\n\
             fi\n\
             cat \"$STATE_DIR/$name.state\"\n\
             ;;\n\
           logs)\n\
             name=\"$1\"\n\
             if [ ! -e \"$STATE_DIR/$name.log\" ]; then\n\
               echo \"no such container: $name\" >&2\n\
               exit 125\n\
             fi\n\
             cat \"$STATE_DIR/$name.log\"\n\
             ;;\n\
           stop)\n\
             name=\"\"\n\
             for arg in \"$@\"; do name=\"$arg\"; done\n\
             if [ ! -e \"$STATE_DIR/$name.state\" ]; then\n\
               echo \"no such container: $name\" >&2\n\
               exit 125\n\
             fi\n\
             rm -f \"$STATE_DIR/$name.running\"\n\
             printf 'stopped|0|false\\n' > \"$STATE_DIR/$name.state\"\n\
             ;;\n\
           *)\n\
             echo \"unexpected command: $cmd\" >&2\n\
             exit 2\n\
             ;;\n\
         esac\n",
        state_dir.display(),
    );
    std::fs::write(&script_path, script)?;
    let mut perms = std::fs::metadata(&script_path)?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script_path, perms)?;
    Ok(script_path)
}

fn sample_spec(run_id: uuid::Uuid) -> runner::RunSpec {
    runner::RunSpec {
        run_id,
        project_slug: "elo".to_owned(),
        target_name: "cbor_reader".to_owned(),
        kind: runner::RunKind::Fuzz,
        image: "ghcr.io/lorenzolfm/elo-fuzz:main".to_owned(),
        command: vec!["/usr/local/bin/garimpo-job-run".to_owned()],
        args: vec!["-max_total_time=10".to_owned()],
        env: std::collections::BTreeMap::new(),
        commit_ref: "deadbeef".to_owned(),
        cpu_millicores: nz(1_000),
        memory_mib: nz(1_024),
        deadline_seconds: nz(60),
        data_mount_path: "/data".to_owned(),
    }
}

#[tokio::test]
async fn podman_runner_drives_submit_poll_logs_cancel_and_capacity() {
    let dir = temp_dir("lifecycle").unwrap();
    let fake_podman = write_fake_podman(&dir).unwrap();
    let data_dir = dir.join("data");
    let mut config = runner::PodmanRunnerConfig::new(data_dir);
    config.binary = fake_podman;
    config.budget.max_concurrent_jobs = std::num::NonZeroU32::new(1).unwrap();
    let podman = runner::PodmanRunner::new(config).unwrap();

    let spec = sample_spec(uuid::Uuid::new_v4());
    let handle = podman.submit(&spec).await.unwrap();
    assert_eq!(podman.poll(&handle).await.unwrap(), runner::JobState::Succeeded);

    let chunk = podman.read_logs(&handle, 0, 1024).await.unwrap();
    assert_eq!(String::from_utf8_lossy(&chunk.bytes), "fuzz done cov: 42\n");
    assert!(chunk.complete);

    let dup = podman.submit(&spec).await.unwrap_err();
    assert!(matches!(dup, runner::RunnerError::AlreadyExists { .. }), "{dup}");

    podman.cancel(&handle).await.unwrap();
    assert_eq!(podman.poll(&handle).await.unwrap(), runner::JobState::Cancelled);

    std::fs::write(dir.join("state").join("busy-job.running"), b"").unwrap();
    let other_spec = sample_spec(uuid::Uuid::new_v4());
    let full = podman.submit(&other_spec).await.unwrap_err();
    assert!(matches!(full, runner::RunnerError::CapacityExceeded { active: 1, max: 1 }), "{full}");

    let missing = runner::JobHandle::parse("garimpo-missing").unwrap();
    assert!(matches!(podman.poll(&missing).await, Err(runner::RunnerError::NotFound { .. })));

    drop(std::fs::remove_dir_all(&dir));
}
