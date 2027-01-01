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
        dictionary: None,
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
             follow=0\n\
             if [ \"${{1:-}}\" = \"--follow\" ]; then\n\
               follow=1\n\
               shift\n\
             fi\n\
             name=\"$1\"\n\
             if [ -e \"$STATE_DIR/$name.missing_logs\" ]; then\n\
               echo \"no such container: $name\" >&2\n\
               sleep 0.05\n\
               exit 125\n\
             fi\n\
             out_pos=0\n\
             err_pos=0\n\
             emit_new() {{\n\
               if [ -e \"$STATE_DIR/$name.stdout\" ]; then\n\
                 size=$(wc -c < \"$STATE_DIR/$name.stdout\" | tr -d ' ')\n\
                 if [ \"$size\" -gt \"$out_pos\" ]; then\n\
                   delta=$((size - out_pos))\n\
                   printf '%s\\n' \"$delta\" >> \"$STATE_DIR/log_bytes.log\"\n\
                   tail -c +\"$((out_pos + 1))\" \"$STATE_DIR/$name.stdout\"\n\
                   out_pos=$size\n\
                 fi\n\
               fi\n\
               if [ -e \"$STATE_DIR/$name.stderr\" ]; then\n\
                 size=$(wc -c < \"$STATE_DIR/$name.stderr\" | tr -d ' ')\n\
                 if [ \"$size\" -gt \"$err_pos\" ]; then\n\
                   delta=$((size - err_pos))\n\
                   printf '%s\\n' \"$delta\" >> \"$STATE_DIR/log_bytes.log\"\n\
                   tail -c +\"$((err_pos + 1))\" \"$STATE_DIR/$name.stderr\" >&2\n\
                   err_pos=$size\n\
                 fi\n\
               fi\n\
             }}\n\
             emit_new\n\
             if [ \"$follow\" -eq 1 ]; then\n\
               while :; do\n\
                 if [ -e \"$STATE_DIR/$name.follow_error\" ]; then\n\
                   rm -f \"$STATE_DIR/$name.follow_error\"\n\
                   echo \"Error: follow lost its container\" >&2\n\
                   sleep 0.05\n\
                   exit 125\n\
                 fi\n\
                 if [ -e \"$STATE_DIR/$name.follow_hangs\" ]; then\n\
                   rm -f \"$STATE_DIR/$name.follow_hangs\"\n\
                   exec sleep 60\n\
                 fi\n\
                 if [ -e \"$STATE_DIR/$name.early_eof\" ]; then\n\
                   rm -f \"$STATE_DIR/$name.early_eof\"\n\
                   break\n\
                 fi\n\
                 state=\"\"\n\
                 if [ -e \"$STATE_DIR/$name.state\" ]; then\n\
                   state=$(cat \"$STATE_DIR/$name.state\")\n\
                 fi\n\
                 case \"$state\" in\n\
                   running\\|*|created\\|*)\n\
                     sleep 0.01\n\
                     emit_new\n\
                     ;;\n\
                   *)\n\
                     emit_new\n\
                     break\n\
                     ;;\n\
                 esac\n\
               done\n\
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

async fn read_non_empty_chunk(
    podman: &runner::PodmanRunner,
    handle: &runner::JobHandle,
    offset: u64,
    max_bytes: usize,
) -> Result<runner::LogChunk, runner::RunnerError> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let chunk = podman.read_logs(handle, offset, max_bytes).await?;
        if !chunk.bytes.is_empty() || chunk.complete {
            return Ok(chunk);
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for streamed log bytes at offset {offset}",
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

async fn wait_until_consumed(marker: &std::path::Path) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    while marker.exists() {
        assert!(tokio::time::Instant::now() < deadline, "fake podman ignored {}", marker.display());
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

fn total_logged_bytes(state_dir: &std::path::Path) -> Result<usize, std::num::ParseIntError> {
    let content = std::fs::read_to_string(state_dir.join("log_bytes.log")).unwrap_or_default();
    let mut total = 0_usize;
    for line in content.lines().filter(|line| !line.is_empty()) {
        total += line.parse::<usize>()?;
    }
    Ok(total)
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
    let chunk1 = read_non_empty_chunk(&podman, &handle, 0, 100).await.unwrap();
    assert_eq!(chunk1.text_lossy(), "alpha\n");
    assert!(!chunk1.complete);

    std::fs::write(&stdout_path, b"alpha\nbeta\n").unwrap();
    let chunk2 = read_non_empty_chunk(&podman, &handle, chunk1.next_offset, 100).await.unwrap();
    assert_eq!(chunk2.text_lossy(), "beta\n");
    assert!(!chunk2.complete);

    std::fs::write(&stdout_path, b"alpha\nbeta\ngamma\n").unwrap();
    std::fs::write(&state_path, b"exited|0|false\n").unwrap();
    assert_eq!(podman.poll(&handle).await.unwrap(), runner::JobState::Succeeded);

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
        vec!["inspect", "logs", "inspect", "inspect", "logs", "stop", "inspect", "logs"],
    );

    drop(std::fs::remove_dir_all(&dir));
}

#[tokio::test]
async fn podman_runner_reads_a_log_once_while_it_grows_and_once_when_the_job_ends() {
    const CHUNK_BYTES: usize = 65_536;

    let dir = temp_dir("stream-follow").unwrap();
    let fake_podman = write_counting_fake_podman(&dir).unwrap();
    let state_dir = dir.join("state");
    let mut config = runner::PodmanRunnerConfig::new(dir.join("data"));
    config.binary = fake_podman;
    let podman = runner::PodmanRunner::new(config).unwrap();
    let cloned = podman.clone();

    let handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
    let state_path = state_dir.join(format!("{}.state", handle.as_str()));
    let stdout_path = state_dir.join(format!("{}.stdout", handle.as_str()));
    let stderr_path = state_dir.join(format!("{}.stderr", handle.as_str()));

    std::fs::write(&state_path, b"running|0|false\n").unwrap();
    let burst1 = vec![b'A'; CHUNK_BYTES * 2 + 1_234];
    std::fs::write(&stdout_path, &burst1).unwrap();

    let mut collected = Vec::new();
    let mut offset = 0_u64;
    let first = read_non_empty_chunk(&podman, &handle, offset, CHUNK_BYTES).await.unwrap();
    assert!(!first.complete);
    collected.extend_from_slice(&first.bytes);
    offset = first.next_offset;

    while collected.len() < burst1.len() {
        let chunk = read_non_empty_chunk(&cloned, &handle, offset, CHUNK_BYTES).await.unwrap();
        assert!(!chunk.complete);
        collected.extend_from_slice(&chunk.bytes);
        offset = chunk.next_offset;
    }
    assert_eq!(collected, burst1);

    for _ in 0..10 {
        let idle = podman.read_logs(&handle, offset, CHUNK_BYTES).await.unwrap();
        assert_eq!(idle.bytes, b"");
        assert_eq!(idle.next_offset, offset);
        assert!(!idle.complete);
    }

    let burst2 = vec![b'B'; CHUNK_BYTES * 2 + 77];
    let mut combined_stdout = burst1.clone();
    combined_stdout.extend_from_slice(&burst2);
    std::fs::write(&stdout_path, &combined_stdout).unwrap();

    while collected.len() < combined_stdout.len() {
        let chunk = read_non_empty_chunk(&podman, &handle, offset, CHUNK_BYTES).await.unwrap();
        assert!(!chunk.complete);
        collected.extend_from_slice(&chunk.bytes);
        offset = chunk.next_offset;
    }
    assert_eq!(collected, combined_stdout);

    let tail_stderr = b"final stderr tail\n".to_vec();
    std::fs::write(&stderr_path, &tail_stderr).unwrap();
    std::fs::write(&state_path, b"exited|0|false\n").unwrap();
    assert_eq!(podman.poll(&handle).await.unwrap(), runner::JobState::Succeeded);

    loop {
        let chunk = cloned.read_logs(&handle, offset, CHUNK_BYTES).await.unwrap();
        collected.extend_from_slice(&chunk.bytes);
        offset = chunk.next_offset;
        if chunk.complete {
            break;
        }
    }

    let combined_stdout_len = combined_stdout.len();
    let mut expected = combined_stdout;
    expected.extend_from_slice(&tail_stderr);
    assert_eq!(collected, expected);

    let invocations = std::fs::read_to_string(state_dir.join("invocations.log")).unwrap();
    let lines: Vec<&str> = invocations.lines().collect();
    assert_eq!(lines, vec!["inspect", "logs", "inspect", "inspect", "logs"]);
    let logged_bytes = total_logged_bytes(&state_dir).unwrap();
    assert!(logged_bytes >= combined_stdout_len + expected.len());
    assert!(logged_bytes <= expected.len() * 2);

    drop(std::fs::remove_dir_all(&dir));
}

#[tokio::test]
async fn podman_runner_follows_a_running_job_again_after_its_stream_ends() {
    for ending in ["early_eof", "follow_error"] {
        let dir = temp_dir(ending).unwrap();
        let fake_podman = write_counting_fake_podman(&dir).unwrap();
        let state_dir = dir.join("state");
        let mut config = runner::PodmanRunnerConfig::new(dir.join("data"));
        config.binary = fake_podman;
        let podman = runner::PodmanRunner::new(config).unwrap();

        let handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
        let file = |suffix: &str| state_dir.join(format!("{}.{suffix}", handle.as_str()));
        std::fs::write(file("state"), b"running|0|false\n").unwrap();
        std::fs::write(file("stdout"), b"part1\n").unwrap();
        let first = read_non_empty_chunk(&podman, &handle, 0, 100).await.unwrap();
        assert_eq!(first.text_lossy(), "part1\n", "{ending}");

        std::fs::write(file(ending), b"").unwrap();
        wait_until_consumed(&file(ending)).await;
        std::fs::write(file("stdout"), b"part1\npart2\n").unwrap();
        let second = read_non_empty_chunk(&podman, &handle, first.next_offset, 100).await.unwrap();
        assert_eq!(second.text_lossy(), "part2\n", "{ending}");
        assert!(!second.complete, "{ending}");

        std::fs::write(file("stdout"), b"part1\npart2\npart3\n").unwrap();
        let third = read_non_empty_chunk(&podman, &handle, second.next_offset, 100).await.unwrap();
        assert_eq!(third.text_lossy(), "part3\n", "{ending}");
        assert!(!third.complete, "{ending}");

        std::fs::write(file("state"), b"exited|0|false\n").unwrap();
        assert_eq!(podman.poll(&handle).await.unwrap(), runner::JobState::Succeeded);
        let last = podman.read_logs(&handle, third.next_offset, 100).await.unwrap();
        assert_eq!(last.bytes, b"", "{ending}");
        assert!(last.complete, "{ending}");

        drop(std::fs::remove_dir_all(&dir));
    }
}

#[tokio::test]
async fn podman_runner_propagates_not_found_and_caps_running_stream_at_max_bytes() {
    const CHUNK_BYTES: usize = 65_536;
    const MAX_LOGS_BYTES: usize = runner::spec::LOG_READ_MAX_BYTES * 2;

    let dir = temp_dir("stream-limits").unwrap();
    let fake_podman = write_counting_fake_podman(&dir).unwrap();
    let state_dir = dir.join("state");
    let mut config = runner::PodmanRunnerConfig::new(dir.join("data"));
    config.binary = fake_podman;
    let podman = runner::PodmanRunner::new(config).unwrap();

    let missing_handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
    std::fs::write(
        state_dir.join(format!("{}.state", missing_handle.as_str())),
        b"running|0|false\n",
    )
    .unwrap();
    std::fs::write(state_dir.join(format!("{}.missing_logs", missing_handle.as_str())), b"")
        .unwrap();

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match podman.read_logs(&missing_handle, 0, 100).await {
            Err(runner::RunnerError::NotFound { .. }) => break,
            Ok(chunk) if chunk.bytes.is_empty() && !chunk.complete => {
                assert!(tokio::time::Instant::now() < deadline, "timed out waiting for NotFound");
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            },
            other => panic!("expected NotFound or empty initial chunk, got {other:?}"),
        }
    }

    std::fs::write(state_dir.join("invocations.log"), b"").unwrap();
    let capped_handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
    let state_path = state_dir.join(format!("{}.state", capped_handle.as_str()));
    let stdout_path = state_dir.join(format!("{}.stdout", capped_handle.as_str()));
    std::fs::write(&state_path, b"running|0|false\n").unwrap();
    std::fs::write(&stdout_path, vec![b'X'; MAX_LOGS_BYTES + 4_096]).unwrap();

    let mut collected = Vec::with_capacity(MAX_LOGS_BYTES);
    let mut offset = 0_u64;
    while collected.len() < MAX_LOGS_BYTES {
        let chunk =
            read_non_empty_chunk(&podman, &capped_handle, offset, CHUNK_BYTES).await.unwrap();
        assert!(!chunk.complete);
        collected.extend_from_slice(&chunk.bytes);
        offset = chunk.next_offset;
    }
    assert_eq!(collected.len(), MAX_LOGS_BYTES);

    let at_cap_running = podman.read_logs(&capped_handle, offset, CHUNK_BYTES).await.unwrap();
    assert_eq!(at_cap_running.bytes, b"");
    assert!(!at_cap_running.complete);

    std::fs::write(&state_path, b"exited|0|false\n").unwrap();
    assert_eq!(podman.poll(&capped_handle).await.unwrap(), runner::JobState::Succeeded);
    let at_cap_terminal = podman.read_logs(&capped_handle, offset, CHUNK_BYTES).await.unwrap();
    assert_eq!(at_cap_terminal.bytes, b"");
    assert!(at_cap_terminal.complete);

    let invocations = std::fs::read_to_string(state_dir.join("invocations.log")).unwrap();
    let logs_spawns = invocations.lines().filter(|&cmd| cmd == "logs").count();
    assert_eq!(logs_spawns, 2);

    drop(std::fs::remove_dir_all(&dir));
}

#[tokio::test]
async fn podman_runner_reads_the_whole_log_of_a_job_that_outlived_its_stream() {
    for ending in ["early_eof", "follow_error", "follow_hangs"] {
        let dir = temp_dir(ending).unwrap();
        let fake_podman = write_counting_fake_podman(&dir).unwrap();
        let state_dir = dir.join("state");
        let mut config = runner::PodmanRunnerConfig::new(dir.join("data"));
        config.binary = fake_podman;
        let podman = runner::PodmanRunner::new(config).unwrap();

        let handle = runner::JobHandle::for_run(uuid::Uuid::new_v4());
        let file = |suffix: &str| state_dir.join(format!("{}.{suffix}", handle.as_str()));
        std::fs::write(file("state"), b"running|0|false\n").unwrap();
        std::fs::write(file("stdout"), b"part1\n").unwrap();
        let live = read_non_empty_chunk(&podman, &handle, 0, 100).await.unwrap();
        assert_eq!(live.text_lossy(), "part1\n", "{ending}");

        std::fs::write(file(ending), b"").unwrap();
        wait_until_consumed(&file(ending)).await;
        std::fs::write(file("stdout"), b"part1\npart2\n").unwrap();
        std::fs::write(file("state"), b"exited|0|false\n").unwrap();
        assert_eq!(podman.poll(&handle).await.unwrap(), runner::JobState::Succeeded);

        let rest = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            podman.read_logs(&handle, live.next_offset, 100),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(rest.text_lossy(), "part2\n", "{ending}");
        assert!(rest.complete, "{ending}");

        drop(std::fs::remove_dir_all(&dir));
    }
}

#[tokio::test]
async fn podman_runner_follows_no_more_logs_than_jobs_it_may_run() {
    let dir = temp_dir("stream-bound").unwrap();
    let fake_podman = write_counting_fake_podman(&dir).unwrap();
    let state_dir = dir.join("state");
    let mut config = runner::PodmanRunnerConfig::new(dir.join("data"));
    config.binary = fake_podman;
    config.budget.max_concurrent_jobs = std::num::NonZeroU32::new(2).unwrap();
    let podman = runner::PodmanRunner::new(config).unwrap();

    let handles = [1, 2, 3].map(|_| runner::JobHandle::for_run(uuid::Uuid::new_v4()));
    let logs_spawns = || {
        let invocations = std::fs::read_to_string(state_dir.join("invocations.log")).unwrap();
        invocations.lines().filter(|&command| command == "logs").count()
    };
    for handle in &handles {
        let file = |suffix: &str| state_dir.join(format!("{}.{suffix}", handle.as_str()));
        std::fs::write(file("state"), b"running|0|false\n").unwrap();
        std::fs::write(file("stdout"), handle.as_str()).unwrap();
        let chunk = read_non_empty_chunk(&podman, handle, 0, 100).await.unwrap();
        assert_eq!(chunk.text_lossy(), handle.as_str());
    }
    assert_eq!(logs_spawns(), 3);

    for handle in &handles[1..] {
        let chunk = podman.read_logs(handle, 0, 100).await.unwrap();
        assert_eq!(chunk.text_lossy(), handle.as_str());
    }
    assert_eq!(logs_spawns(), 3);

    let evicted = read_non_empty_chunk(&podman, &handles[0], 0, 100).await.unwrap();
    assert_eq!(evicted.text_lossy(), handles[0].as_str());
    assert_eq!(logs_spawns(), 4);

    drop(podman);
    drop(std::fs::remove_dir_all(&dir));
}
