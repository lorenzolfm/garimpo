#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt as _;
#[cfg(target_os = "linux")]
use tokio::io::AsyncReadExt as _;
#[cfg(target_os = "linux")]
use tokio::io::AsyncWriteExt as _;

#[cfg(target_os = "linux")]
fn unique_short_dir(prefix: &str) -> std::io::Result<std::path::PathBuf> {
    let id = uuid::Uuid::new_v4().as_simple().to_string();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", &id[..10]));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn observer_binary_serves_readonly_snapshot_and_cleans_up_on_sigterm() {
    let dir = unique_short_dir("obs-bin").unwrap();
    let sock = dir.join("obs.sock");
    let bin = env!("CARGO_BIN_EXE_garimpo-worker");

    let mut child = tokio::process::Command::new(bin)
        .args([
            "observe-nix-daemon",
            "--socket",
            sock.to_str().unwrap(),
            "--daemon-memory-limit-bytes",
            "2147483648",
            "--daemon-cpu-limit-millicores",
            "4000",
            "--sample-interval-ms",
            "100",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();

    for _ in 0..50 {
        if sock.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(sock.exists(), "observer did not create socket at {}", sock.display());
    let mode = std::fs::symlink_metadata(&sock).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    let mut stream = tokio::net::UnixStream::connect(&sock).await.unwrap();
    let _ = stream.write_all(b"MUTATE /delete/everything\n").await;
    let mut raw = Vec::new();
    match stream.read_to_end(&mut raw).await {
        Ok(_) => {},
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset && !raw.is_empty() => {},
        Err(error) => panic!("reading observer snapshot failed: {error}"),
    }
    let snapshot = garimpo_worker::daemon_observer::parse_and_validate_snapshot(&raw).unwrap();
    assert_eq!(snapshot.version, garimpo_worker::daemon_observer::PROTOCOL_VERSION);
    assert_eq!(snapshot.headroom.memory_limit_mib, Some(2_048));
    assert_eq!(snapshot.headroom.cpu_limit_millicores, Some(4_000));

    let pid = rustix::process::Pid::from_raw(i32::try_from(child.id().unwrap()).unwrap()).unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
    let status = tokio::time::timeout(std::time::Duration::from_secs(5), child.wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success(), "observer exited abnormally after SIGTERM: {status}");
    assert!(!sock.exists(), "observer should unlink its socket on clean shutdown");

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "linux")]
fn can_run_unshared_nix_daemon() -> bool {
    let unshare_ok = std::process::Command::new("unshare")
        .args(["--user", "--map-current-user", "--pid", "--fork", "--mount-proc", "--", "true"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !unshare_ok {
        return false;
    }
    std::process::Command::new("nix-daemon")
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "linux")]
fn parse_ground_truth(text: &str) -> Option<(u64, u64)> {
    let mut hwm_kib = None;
    let mut cpu_ticks = None;
    for line in text.lines() {
        if let Some((_, rhs)) = line.split_once("GROUND_TRUTH_HWM_KIB=") {
            hwm_kib = rhs.trim().parse::<u64>().ok();
        } else if let Some((_, rhs)) = line.split_once("GROUND_TRUTH_CPU_TICKS=") {
            cpu_ticks = rhs.trim().parse::<u64>().ok();
        }
    }
    Some((hwm_kib?, cpu_ticks?))
}

#[cfg(target_os = "linux")]
async fn run_unshared_nix_build(
    etc_dir: &std::path::Path,
    home_dir: &std::path::Path,
    daemon_sock: &std::path::Path,
    observer_sock: &std::path::Path,
    drv_path: &str,
) -> Result<(garimpo_worker::resources::MeasuredResources, String), String> {
    let obs_target = garimpo_worker::daemon_observer::NixBuildObserverTarget::new(
        observer_sock.to_path_buf(),
        drv_path.to_owned(),
    );
    let observed_drvs = std::sync::Arc::clone(&obs_target.observed_drvs);
    let nix_remote = format!("unix://{}", daemon_sock.display());
    let drv_target = format!("{drv_path}^*");

    let mut child = tokio::process::Command::new("unshare")
        .args([
            "--user",
            "--map-current-user",
            "--pid",
            "--fork",
            "--mount-proc",
            "--",
            "nix",
            "build",
            "--no-link",
            "--print-build-logs",
            &drv_target,
        ])
        .env("NIX_CONF_DIR", etc_dir)
        .env("NIX_REMOTE", &nix_remote)
        .env("HOME", home_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("spawn unshare nix build failed: {error}"))?;

    let pid = child.id().ok_or_else(|| "spawned nix build has no pid".to_owned())?;
    let sampler = garimpo_worker::resources::ResourceSampler::start(
        pid,
        garimpo_worker::resources::MeasureTarget::NixBuildObserver(obs_target),
    );

    let mut stderr = child.stderr.take().ok_or_else(|| "missing stderr pipe".to_owned())?;
    let stderr_task = tokio::spawn(async move {
        let mut scanner = garimpo_worker::daemon_observer::StderrDrvLineScanner::new(observed_drvs);
        let mut all = Vec::new();
        let mut buf = [0_u8; 4096];
        loop {
            match stderr.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    scanner.push(&buf[..n]);
                    all.extend_from_slice(&buf[..n]);
                },
            }
        }
        scanner.finish();
        String::from_utf8_lossy(&all).into_owned()
    });

    let status = child.wait().await.map_err(|error| format!("wait failed: {error}"))?;
    let stderr_text = stderr_task.await.map_err(|error| format!("stderr task failed: {error}"))?;
    let measured = sampler.finish().await;
    if !status.success() {
        return Err(format!("nix build failed ({status}):\n{stderr_text}"));
    }
    Ok((measured, stderr_text))
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn separate_pid_namespaces_measure_known_workloads_and_tell_two_apart() {
    if !can_run_unshared_nix_daemon() {
        return;
    }

    let dir = unique_short_dir("obs-ns").unwrap();
    let etc_dir = dir.join("etc");
    let tmp_dir = dir.join("tmp");
    let home_dir = dir.join("home");
    let root_dir = dir.join("root");
    std::fs::create_dir_all(&etc_dir).unwrap();
    std::fs::create_dir_all(&tmp_dir).unwrap();
    std::fs::create_dir_all(&home_dir).unwrap();
    std::fs::create_dir_all(&root_dir).unwrap();

    std::fs::write(
        etc_dir.join("nix.conf"),
        concat!(
            "sandbox = false\n",
            "substituters =\n",
            "experimental-features = nix-command flakes\n",
            "build-users-group =\n",
            "max-jobs = 4\n",
        ),
    )
    .unwrap();

    let daemon_sock = root_dir.join("nix/var/nix/daemon-socket/socket");
    let obs_sock = dir.join("obs.sock");
    let bin = env!("CARGO_BIN_EXE_garimpo-worker");
    let daemon_pod_script = format!(
        "trap 'kill $(jobs -p) 2>/dev/null || true' EXIT TERM INT; \
         nix-daemon --store 'local?root={root}' & \
         {bin} observe-nix-daemon \
           --socket '{obs}' \
           --daemon-memory-limit-bytes 2147483648 \
           --daemon-cpu-limit-millicores 4000 \
           --sample-interval-ms 100 & \
         wait",
        root = root_dir.display(),
        bin = bin,
        obs = obs_sock.display(),
    );

    let mut daemon_pod = tokio::process::Command::new("unshare")
        .args([
            "--user",
            "--map-current-user",
            "--pid",
            "--fork",
            "--mount-proc",
            "--kill-child",
            "--",
            "sh",
            "-c",
            &daemon_pod_script,
        ])
        .env("NIX_CONF_DIR", &etc_dir)
        .env("NIX_REMOTE", format!("local?root={}", root_dir.display()))
        .env("TMPDIR", &tmp_dir)
        .env("HOME", &home_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .unwrap();

    for _ in 0..100 {
        if daemon_sock.exists() && obs_sock.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(daemon_sock.exists(), "nix-daemon socket did not appear");
    assert!(obs_sock.exists(), "observer socket did not appear");

    let nix_expr = r#"
let
  mkWorkload = name: doublings: iters: derivation {
    inherit name;
    system = builtins.currentSystem;
    builder = "/bin/sh";
    args = [
      "-c"
      ''
        s=0123456789abcdef
        n=0
        while [ "$n" -lt ${toString doublings} ]; do
          s="$s$s"
          n=$((n + 1))
        done
        i=0
        while [ "$i" -lt ${toString iters} ]; do
          i=$((i + 1))
        done
        while IFS= read -r line; do
          case "$line" in
            VmHWM:*)
              set -- $line
              echo "GROUND_TRUTH_HWM_KIB=$2"
              ;;
          esac
        done < /proc/self/status
        read -r _ _ _ _ _ _ _ _ _ _ _ _ _ utime stime _ < /proc/self/stat
        echo "GROUND_TRUTH_CPU_TICKS=$((utime + stime))"
        echo "$n" > "$out"
      ''
    ];
  };
in {
  large = mkWorkload "obs-large" 22 500000;
  small = mkWorkload "obs-small" 20 500000;
  shared = mkWorkload "obs-shared" 21 500000;
}
"#;
    let nix_file = dir.join("workloads.nix");
    std::fs::write(&nix_file, nix_expr).unwrap();

    let nix_remote = format!("unix://{}", daemon_sock.display());
    let instantiate = |attr: &str| {
        let output = std::process::Command::new("nix-instantiate")
            .args([nix_file.to_str().unwrap(), "-A", attr])
            .env("NIX_CONF_DIR", &etc_dir)
            .env("NIX_REMOTE", &nix_remote)
            .env("HOME", &home_dir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "nix-instantiate {attr} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    let drv_large = instantiate("large");
    let drv_small = instantiate("small");
    let drv_shared = instantiate("shared");

    let (large_out, small_out) = tokio::join!(
        run_unshared_nix_build(&etc_dir, &home_dir, &daemon_sock, &obs_sock, &drv_large),
        run_unshared_nix_build(&etc_dir, &home_dir, &daemon_sock, &obs_sock, &drv_small),
    );
    let (large_res, large_err) = large_out.unwrap();
    let (small_res, small_err) = small_out.unwrap();

    let ticks_per_sec = rustix::param::clock_ticks_per_second().max(1);
    let (large_hwm_kib, large_ticks) = parse_ground_truth(&large_err).unwrap();
    let (small_hwm_kib, small_ticks) = parse_ground_truth(&small_err).unwrap();
    let large_truth_mib = large_hwm_kib.div_ceil(1024);
    let small_truth_mib = small_hwm_kib.div_ceil(1024);
    let large_truth_cpu_ms = large_ticks.saturating_mul(1_000) / ticks_per_sec;
    let small_truth_cpu_ms = small_ticks.saturating_mul(1_000) / ticks_per_sec;

    let large_peak = large_res.peak_memory_mib.expect("large build must record peak memory");
    let small_peak = small_res.peak_memory_mib.expect("small build must record peak memory");
    let large_cpu = large_res.cpu_time_ms.expect("large build must record CPU time");
    let small_cpu = small_res.cpu_time_ms.expect("small build must record CPU time");
    assert!(large_res.cpu_cores_millicores.is_some());
    assert!(small_res.cpu_cores_millicores.is_some());

    let large_mem_diff = u64::from(large_peak).abs_diff(large_truth_mib);
    let small_mem_diff = u64::from(small_peak).abs_diff(small_truth_mib);
    assert!(
        large_mem_diff <= (large_truth_mib / 10).max(4),
        "large peak_mib={large_peak} diverged from truth={large_truth_mib}"
    );
    assert!(
        small_mem_diff <= (small_truth_mib / 10).max(4),
        "small peak_mib={small_peak} diverged from truth={small_truth_mib}"
    );
    assert!(
        large_peak >= small_peak.saturating_mul(2),
        "two concurrent builds must be told apart: large={large_peak} MiB, small={small_peak} MiB"
    );
    assert!(
        large_cpu.abs_diff(large_truth_cpu_ms) <= 250,
        "large cpu_ms={large_cpu} diverged from truth={large_truth_cpu_ms}"
    );
    assert!(
        small_cpu.abs_diff(small_truth_cpu_ms) <= 250,
        "small cpu_ms={small_cpu} diverged from truth={small_truth_cpu_ms}"
    );

    let (first_shared, second_shared) = tokio::join!(
        run_unshared_nix_build(&etc_dir, &home_dir, &daemon_sock, &obs_sock, &drv_shared),
        async {
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            run_unshared_nix_build(&etc_dir, &home_dir, &daemon_sock, &obs_sock, &drv_shared).await
        }
    );
    let shared_first = first_shared.unwrap();
    let shared_second = second_shared.unwrap();
    let measured_count = usize::from(shared_first.0.peak_memory_mib.is_some())
        + usize::from(shared_second.0.peak_memory_mib.is_some());
    assert_eq!(
        measured_count, 1,
        "shared derivation must attribute measurement solely to the lock owner: first={:?}, \
         second={:?}",
        shared_first.0, shared_second.0
    );

    let host_cores = garimpo_worker::HostInfo::detect().unwrap().cpu_cores().get();
    let headroom_sampler =
        garimpo_worker::headroom::HeadroomSampler::new(host_cores, true, None, None)
            .with_nix_daemon_observer(Some(obs_sock.clone()));
    let headroom = headroom_sampler.sample(None).await.unwrap();
    assert!(
        headroom.memory_available_mib.is_some_and(|v| v <= 2_048),
        "headroom memory must be bounded by daemon 2048 MiB limit: {headroom:?}"
    );
    assert!(
        headroom.cores_free_millicores.is_some_and(|v| v <= 4_000),
        "headroom cores must be bounded by daemon 4000m limit: {headroom:?}"
    );

    if let Some(pid_raw) = daemon_pod.id()
        && let Ok(pid_i32) = i32::try_from(pid_raw)
        && let Some(pgid) = rustix::process::Pid::from_raw(pid_i32)
    {
        let _ = rustix::process::kill_process_group(pgid, rustix::process::Signal::TERM);
    }
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), daemon_pod.wait()).await;
    let _ = daemon_pod.kill().await;
    let _ = std::fs::remove_dir_all(&dir);
}
