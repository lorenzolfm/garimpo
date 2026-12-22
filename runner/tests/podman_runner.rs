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
           container)\n\
             printf '%s\\n' \"$*\" >> \"$STATE_DIR/prunes\"\n\
             ;;\n\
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
             case \"$*\" in\n\
               *not-pulled*)\n\
                 echo \"Error: not-pulled: image not known\" >&2\n\
                 exit 125\n\
                 ;;\n\
             esac\n\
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
             printf 'exited|143|false\\n' > \"$STATE_DIR/$name.state\"\n\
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
        seed_corpus_dir: None,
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
    assert_eq!(
        podman.poll(&handle).await.unwrap(),
        runner::JobState::Failed {
            exit_code: Some(143),
            reason: "exited with status 143".to_owned(),
        },
    );

    std::fs::write(dir.join("state").join("busy-job.running"), b"").unwrap();
    let other_spec = sample_spec(uuid::Uuid::new_v4());
    let full = podman.submit(&other_spec).await.unwrap_err();
    assert!(matches!(full, runner::RunnerError::CapacityExceeded { active: 1, max: 1 }), "{full}");

    let prunes = std::fs::read_to_string(dir.join("state").join("prunes")).unwrap();
    assert_eq!(
        prunes.lines().next(),
        Some("prune --force --filter=label=app=garimpo-job --filter=until=48h"),
    );

    std::fs::remove_file(dir.join("state").join("busy-job.running")).unwrap();
    let mut unpulled = sample_spec(uuid::Uuid::new_v4());
    unpulled.image = "ghcr.io/lorenzolfm/not-pulled:main".to_owned();
    let absent = podman.submit(&unpulled).await.unwrap_err();
    assert_eq!(
        absent.to_string(),
        "image 'ghcr.io/lorenzolfm/not-pulled:main' is not on this machine yet",
    );

    let missing = runner::JobHandle::parse("garimpo-missing").unwrap();
    assert!(matches!(podman.poll(&missing).await, Err(runner::RunnerError::NotFound { .. })));

    drop(std::fs::remove_dir_all(&dir));
}

fn write_counting_fake_podman(dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let script_path = dir.join("counting-podman.sh");
    let state_dir = dir.join("state");
    std::fs::create_dir_all(&state_dir)?;
    let script = format!(
        "#!/bin/sh\n\
         set -eu\n\
         STATE_DIR=\"{}\"\n\
         cmd=\"$1\"\n\
         shift\n\
         printf '%s\\n' \"$cmd\" >> \"$STATE_DIR/invocations.log\"\n\
         case \"$cmd\" in\n\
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
             if [ -e \"$STATE_DIR/$name.stdout\" ]; then\n\
               cat \"$STATE_DIR/$name.stdout\"\n\
             fi\n\
             if [ -e \"$STATE_DIR/$name.stderr\" ]; then\n\
               cat \"$STATE_DIR/$name.stderr\" >&2\n\
             fi\n\
             ;;\n\
           stop)\n\
             name=\"\"\n\
             for arg in \"$@\"; do name=\"$arg\"; done\n\
             printf 'exited|143|false\\n' > \"$STATE_DIR/$name.state\"\n\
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

#[tokio::test]
async fn podman_runner_caches_terminal_logs_across_chunked_reads_and_preserves_truncation() {
    const CHUNK_BYTES: usize = 65_536;
    const MAX_LOGS_BYTES: usize = runner::spec::LOG_READ_MAX_BYTES * 2;

    let dir = temp_dir("cache-chunks").unwrap();
    let fake_podman = write_counting_fake_podman(&dir).unwrap();
    let state_dir = dir.join("state");
    let mut config = runner::PodmanRunnerConfig::new(dir.join("data"));
    config.binary = fake_podman;
    let podman = runner::PodmanRunner::new(config).unwrap();
    let cloned = podman.clone();

    let handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
    let stdout_bytes = vec![b'A'; CHUNK_BYTES * 3 + 17];
    let stderr_bytes = b"stderr-tail-line\n".to_vec();
    std::fs::write(state_dir.join(format!("{}.state", handle.as_str())), b"exited|0|false\n")
        .unwrap();
    std::fs::write(state_dir.join(format!("{}.stdout", handle.as_str())), &stdout_bytes).unwrap();
    std::fs::write(state_dir.join(format!("{}.stderr", handle.as_str())), &stderr_bytes).unwrap();

    let mut expected = stdout_bytes.clone();
    expected.extend_from_slice(&stderr_bytes);

    let mut collected = Vec::with_capacity(expected.len());
    let mut offset = 0_u64;
    let mut step = 0_usize;
    loop {
        let reader = if step % 2 == 0 { &podman } else { &cloned };
        let chunk = reader.read_logs(&handle, offset, CHUNK_BYTES).await.unwrap();
        collected.extend_from_slice(&chunk.bytes);
        offset = chunk.next_offset;
        step += 1;
        if chunk.complete {
            break;
        }
        assert_eq!(chunk.bytes.len(), CHUNK_BYTES);
    }

    assert_eq!(step, 4);
    assert_eq!(collected, expected);

    let zero_start = podman.read_logs(&handle, 0, 0).await.unwrap();
    assert_eq!(zero_start.bytes, b"");
    assert_eq!(zero_start.next_offset, 0);
    assert!(!zero_start.complete);

    let past_eof_offset = u64::try_from(expected.len() + 42).unwrap();
    let past_eof = cloned.read_logs(&handle, past_eof_offset, CHUNK_BYTES).await.unwrap();
    assert_eq!(past_eof.bytes, b"");
    assert_eq!(past_eof.next_offset, past_eof_offset);
    assert!(past_eof.complete);

    let invocations = std::fs::read_to_string(state_dir.join("invocations.log")).unwrap();
    let lines: Vec<&str> = invocations.lines().collect();
    assert_eq!(lines, vec!["inspect", "logs"]);

    std::fs::write(state_dir.join("invocations.log"), b"").unwrap();
    let big_handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
    let big_stdout = vec![b'S'; MAX_LOGS_BYTES - 10];
    let big_stderr = vec![b'E'; 100];
    std::fs::write(state_dir.join(format!("{}.state", big_handle.as_str())), b"exited|0|false\n")
        .unwrap();
    std::fs::write(state_dir.join(format!("{}.stdout", big_handle.as_str())), &big_stdout).unwrap();
    std::fs::write(state_dir.join(format!("{}.stderr", big_handle.as_str())), &big_stderr).unwrap();

    let mut big_collected = Vec::with_capacity(MAX_LOGS_BYTES);
    let mut big_offset = 0_u64;
    loop {
        let chunk = podman.read_logs(&big_handle, big_offset, CHUNK_BYTES).await.unwrap();
        big_collected.extend_from_slice(&chunk.bytes);
        big_offset = chunk.next_offset;
        if chunk.complete {
            break;
        }
    }

    assert_eq!(big_collected.len(), MAX_LOGS_BYTES);
    assert!(big_collected[..MAX_LOGS_BYTES - 10].iter().all(|&b| b == b'S'));
    assert!(big_collected[MAX_LOGS_BYTES - 10..].iter().all(|&b| b == b'E'));

    let big_invocations = std::fs::read_to_string(state_dir.join("invocations.log")).unwrap();
    let big_lines: Vec<&str> = big_invocations.lines().collect();
    assert_eq!(big_lines, vec!["inspect", "logs"]);

    drop(std::fs::remove_dir_all(&dir));
}

#[tokio::test]
async fn podman_runner_bypasses_cache_for_running_containers_and_evicts_on_cancel() {
    let dir = temp_dir("cache-edge").unwrap();
    let fake_podman = write_counting_fake_podman(&dir).unwrap();
    let state_dir = dir.join("state");
    let mut config = runner::PodmanRunnerConfig::new(dir.join("data"));
    config.binary = fake_podman;
    let podman = runner::PodmanRunner::new(config).unwrap();

    let handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
    let state_path = state_dir.join(format!("{}.state", handle.as_str()));
    let stdout_path = state_dir.join(format!("{}.stdout", handle.as_str()));

    std::fs::write(&state_path, b"running|0|false\n").unwrap();
    std::fs::write(&stdout_path, b"alpha\n").unwrap();
    let chunk1 = podman.read_logs(&handle, 0, 100).await.unwrap();
    assert_eq!(chunk1.text_lossy(), "alpha\n");
    assert!(!chunk1.complete);

    std::fs::write(&stdout_path, b"alpha\nbeta\n").unwrap();
    let chunk2 = podman.read_logs(&handle, chunk1.next_offset, 100).await.unwrap();
    assert_eq!(chunk2.text_lossy(), "beta\n");
    assert!(!chunk2.complete);

    std::fs::write(&state_path, b"exited|0|false\n").unwrap();
    std::fs::write(&stdout_path, b"alpha\nbeta\ngamma\n").unwrap();
    let term1 = podman.read_logs(&handle, 0, 11).await.unwrap();
    assert_eq!(term1.text_lossy(), "alpha\nbeta\n");
    assert!(!term1.complete);

    let term2 = podman.read_logs(&handle, term1.next_offset, 100).await.unwrap();
    assert_eq!(term2.text_lossy(), "gamma\n");
    assert!(term2.complete);

    podman.cancel(&handle).await.unwrap();
    std::fs::write(&stdout_path, b"reloaded\n").unwrap();
    let after_cancel = podman.read_logs(&handle, 0, 100).await.unwrap();
    assert_eq!(after_cancel.text_lossy(), "reloaded\n");
    assert!(after_cancel.complete);

    let invocations = std::fs::read_to_string(state_dir.join("invocations.log")).unwrap();
    let lines: Vec<&str> = invocations.lines().collect();
    assert_eq!(
        lines,
        vec!["inspect", "logs", "inspect", "logs", "inspect", "logs", "stop", "inspect", "logs",],
    );

    drop(std::fs::remove_dir_all(&dir));
}
