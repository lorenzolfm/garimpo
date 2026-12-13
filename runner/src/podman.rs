pub const DEFAULT_PODMAN_BINARY: &str = "podman";
pub const DEFAULT_PIDS_LIMIT: std::num::NonZeroU32 = crate::spec::nonzero_u32(256);
pub const CANCEL_STOP_SECONDS: &str = "10";

const MAX_ACTIVE_CONTAINERS_OUTPUT_BYTES: usize = 65_536;
const MAX_INSPECT_OUTPUT_BYTES: usize = 4_096;
const MAX_CONTROL_OUTPUT_BYTES: usize = 65_536;
const MAX_LOGS_OUTPUT_BYTES: usize = crate::spec::LOG_READ_MAX_BYTES * 2;
const PODMAN_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

const _: () = assert!(MAX_ACTIVE_CONTAINERS_OUTPUT_BYTES > 0);
const _: () = assert!(MAX_INSPECT_OUTPUT_BYTES > 0);
const _: () = assert!(MAX_CONTROL_OUTPUT_BYTES > 0);
const _: () = assert!(MAX_LOGS_OUTPUT_BYTES >= crate::spec::LOG_READ_MAX_BYTES);

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct PodmanRunnerConfig {
    pub binary: std::path::PathBuf,
    pub data_dir: std::path::PathBuf,
    pub run_as_user: std::num::NonZeroU32,
    pub run_as_group: std::num::NonZeroU32,
    pub tmp_size_limit_mib: std::num::NonZeroU32,
    pub pids_limit: std::num::NonZeroU32,
    pub budget: crate::spec::ResourceBudget,
}

impl PodmanRunnerConfig {
    #[must_use]
    pub fn new(data_dir: std::path::PathBuf) -> Self {
        Self {
            binary: std::path::PathBuf::from(DEFAULT_PODMAN_BINARY),
            data_dir,
            run_as_user: crate::k8s_manifest::DEFAULT_RUN_AS_USER,
            run_as_group: crate::k8s_manifest::DEFAULT_RUN_AS_GROUP,
            tmp_size_limit_mib: crate::k8s_manifest::DEFAULT_TMP_SIZE_LIMIT_MIB,
            pids_limit: DEFAULT_PIDS_LIMIT,
            budget: crate::spec::ResourceBudget::default(),
        }
    }

    pub fn validate(&self) -> Result<(), crate::error::RunnerError> {
        if self.binary.as_os_str().is_empty() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "binary",
                reason: "must not be empty".to_owned(),
            });
        }
        if self.data_dir.as_os_str().is_empty() {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "data_dir",
                reason: "must not be empty".to_owned(),
            });
        }
        let Some(data_dir_str) = self.data_dir.to_str() else {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "data_dir",
                reason: "must be valid UTF-8 for podman volume mount".to_owned(),
            });
        };
        if data_dir_str.contains(':')
            || data_dir_str.contains('\0')
            || data_dir_str.chars().any(char::is_control)
        {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "data_dir",
                reason: "must not contain ':', NUL, or control characters".to_owned(),
            });
        }
        Ok(())
    }
}

#[must_use]
fn format_cpu_cores(millicores: std::num::NonZeroU32) -> String {
    let total = millicores.get();
    let whole = total / 1_000;
    let frac = total % 1_000;
    format!("{whole}.{frac:03}")
}

pub fn build_podman_run_args(
    spec: &crate::spec::RunSpec,
    config: &PodmanRunnerConfig,
) -> Result<Vec<String>, crate::error::RunnerError> {
    config.validate()?;
    spec.validate_for_k8s(&config.budget)?;

    let handle = crate::spec::JobHandle::for_run(spec.run_id);
    let uid = config.run_as_user.get();
    let gid = config.run_as_group.get();
    let tmp_limit = config.tmp_size_limit_mib.get();
    let pids_limit = config.pids_limit.get();
    let cpus = format_cpu_cores(spec.cpu_millicores);
    let memory = format!("{}m", spec.memory_mib.get());
    let Some(data_dir_str) = config.data_dir.to_str() else {
        unreachable!("validated UTF-8 data_dir");
    };
    let data_mount = spec.data_mount_path.as_str();

    assert!(uid > 0);
    assert!(gid > 0);
    assert!(tmp_limit > 0);
    assert!(pids_limit > 0);
    assert_ne!(data_mount, "/");
    assert_ne!(data_mount, "/tmp");

    let tmpfs_opts = match spec.kind {
        crate::spec::RunKind::Fuzz => {
            format!("--tmpfs=/tmp:rw,noexec,nosuid,nodev,size={tmp_limit}m")
        },
        crate::spec::RunKind::Mutation => format!("--tmpfs=/tmp:rw,nosuid,nodev,size={tmp_limit}m"),
    };
    let mut args = vec![
        "run".to_owned(),
        "--detach".to_owned(),
        "--name".to_owned(),
        handle.as_str().to_owned(),
        "--network=none".to_owned(),
        "--read-only".to_owned(),
        "--cap-drop=ALL".to_owned(),
        "--security-opt=no-new-privileges:true".to_owned(),
        "--init".to_owned(),
        format!("--timeout={}", spec.deadline_seconds.get()),
        format!("--pids-limit={pids_limit}"),
        format!("--user={uid}:{gid}"),
        format!("--cpus={cpus}"),
        format!("--memory={memory}"),
        format!("--memory-swap={memory}"),
        tmpfs_opts,
        format!("--volume={data_dir_str}:{data_mount}:rw,nodev,nosuid"),
        format!(
            "--label={}={}",
            crate::k8s_manifest::APP_LABEL,
            crate::k8s_manifest::APP_JOB_VALUE,
        ),
        format!(
            "--label={}={}",
            crate::k8s_manifest::MANAGED_BY_LABEL,
            crate::k8s_manifest::MANAGED_BY_VALUE,
        ),
        format!("--label={}={}", crate::k8s_manifest::RUN_ID_LABEL, spec.run_id),
        format!(
            "--label={}={}",
            crate::k8s_manifest::PROJECT_LABEL,
            crate::k8s_manifest::sanitize_label_value(&spec.project_slug),
        ),
        format!(
            "--label={}={}",
            crate::k8s_manifest::TARGET_LABEL,
            crate::k8s_manifest::sanitize_label_value(&spec.target_name),
        ),
        format!("--label={}={}", crate::k8s_manifest::KIND_LABEL, spec.kind.as_str()),
        format!("--annotation={}={}", crate::k8s_manifest::COMMIT_REF_ANNOTATION, spec.commit_ref),
    ];

    let mut env_map = std::collections::BTreeMap::new();
    for (key, value) in &spec.env {
        assert!(!crate::spec::is_reserved_env_key(key));
        let previous = env_map.insert(key.clone(), value.clone());
        assert!(previous.is_none());
    }
    for (key, value) in [
        ("GARIMPO_RUN_ID", spec.run_id.to_string()),
        ("GARIMPO_PROJECT", spec.project_slug.clone()),
        ("GARIMPO_TARGET", spec.target_name.clone()),
        ("GARIMPO_KIND", spec.kind.as_str().to_owned()),
        ("GARIMPO_COMMIT_REF", spec.commit_ref.clone()),
        ("GARIMPO_TIME_BUDGET_SECONDS", spec.deadline_seconds.get().to_string()),
        ("GARIMPO_DATA_DIR", data_mount.to_owned()),
        ("HOME", "/tmp".to_owned()),
        ("TMPDIR", "/tmp".to_owned()),
    ] {
        let previous = env_map.insert(key.to_owned(), value);
        assert!(previous.is_none());
    }
    for (key, value) in env_map {
        args.push("--env".to_owned());
        args.push(format!("{key}={value}"));
    }

    let mut trailing_command: &[String] = &[];
    if let Some((entrypoint, rest)) = spec.command.split_first() {
        args.push("--entrypoint".to_owned());
        args.push(entrypoint.clone());
        trailing_command = rest;
    }

    args.push("--".to_owned());
    args.push(spec.image.clone());
    args.extend(trailing_command.iter().cloned());
    args.extend(spec.args.iter().cloned());

    Ok(args)
}

#[derive(Clone, Debug)]
pub struct PodmanRunner {
    config: PodmanRunnerConfig,
    submit_lock: std::sync::Arc<tokio::sync::Mutex<()>>,
}

impl PodmanRunner {
    pub fn new(config: PodmanRunnerConfig) -> Result<Self, crate::error::RunnerError> {
        config.validate()?;
        Ok(Self { config, submit_lock: std::sync::Arc::new(tokio::sync::Mutex::new(())) })
    }

    #[must_use]
    pub const fn config(&self) -> &PodmanRunnerConfig {
        &self.config
    }

    async fn run_command(
        &self,
        args: &[String],
        max_stdout_bytes: usize,
        max_stderr_bytes: usize,
        context: &'static str,
    ) -> Result<std::process::Output, crate::error::RunnerError> {
        use tokio::io::AsyncReadExt as _;

        assert!(max_stdout_bytes > 0);
        assert!(max_stderr_bytes > 0);

        let mut child = tokio::process::Command::new(&self.config.binary)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|source| crate::error::RunnerError::Io { context, source })?;

        let Some(stdout_pipe) = child.stdout.take() else {
            unreachable!("stdout was piped");
        };
        let Some(stderr_pipe) = child.stderr.take() else {
            unreachable!("stderr was piped");
        };

        let read_bounded = async move {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let stdout_cap = u64::try_from(max_stdout_bytes.saturating_add(1)).unwrap_or(u64::MAX);
            let stderr_cap = u64::try_from(max_stderr_bytes.saturating_add(1)).unwrap_or(u64::MAX);
            let mut stdout_reader = stdout_pipe.take(stdout_cap);
            let mut stderr_reader = stderr_pipe.take(stderr_cap);
            let (stdout_res, stderr_res) = tokio::join!(
                stdout_reader.read_to_end(&mut stdout),
                stderr_reader.read_to_end(&mut stderr),
            );
            stdout_res.map_err(|source| crate::error::RunnerError::Io { context, source })?;
            stderr_res.map_err(|source| crate::error::RunnerError::Io { context, source })?;
            let status = child
                .wait()
                .await
                .map_err(|source| crate::error::RunnerError::Io { context, source })?;
            Ok::<_, crate::error::RunnerError>(std::process::Output { status, stdout, stderr })
        };

        tokio::time::timeout(PODMAN_COMMAND_TIMEOUT, read_bounded).await.map_err(|_elapsed| {
            crate::error::RunnerError::Parse {
                context,
                message: format!("podman command timed out after {PODMAN_COMMAND_TIMEOUT:?}"),
            }
        })?
    }

    async fn active_job_count(&self) -> Result<u32, crate::error::RunnerError> {
        let args = vec![
            "ps".to_owned(),
            "--filter".to_owned(),
            format!(
                "label={}={}",
                crate::k8s_manifest::APP_LABEL,
                crate::k8s_manifest::APP_JOB_VALUE,
            ),
            "--format".to_owned(),
            "{{.Names}}".to_owned(),
        ];
        let output = self
            .run_command(
                &args,
                MAX_ACTIVE_CONTAINERS_OUTPUT_BYTES,
                MAX_CONTROL_OUTPUT_BYTES,
                "list active podman garimpo jobs",
            )
            .await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(crate::error::RunnerError::Parse {
                context: "podman ps",
                message: format!("podman ps exited with {}: {stderr}", output.status),
            });
        }
        if output.stdout.len() > MAX_ACTIVE_CONTAINERS_OUTPUT_BYTES {
            return Err(crate::error::RunnerError::Parse {
                context: "podman ps",
                message: format!(
                    "podman ps output exceeded {MAX_ACTIVE_CONTAINERS_OUTPUT_BYTES} bytes"
                ),
            });
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let count = stdout.lines().filter(|line| !line.trim().is_empty()).count();
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }
}

fn parse_inspect_state(raw: &str) -> Result<crate::spec::JobState, crate::error::RunnerError> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split('|').collect();
    let [status, exit_code_raw, oom_raw] = parts.as_slice() else {
        return Err(crate::error::RunnerError::Parse {
            context: "podman inspect",
            message: format!("expected 'status|exit_code|oom_killed', got {trimmed:?}"),
        });
    };
    let exit_code: i32 =
        exit_code_raw.parse().map_err(|error| crate::error::RunnerError::Parse {
            context: "podman inspect exit code",
            message: format!("invalid exit code {exit_code_raw:?}: {error}"),
        })?;
    let oom_killed = match *oom_raw {
        "true" => true,
        "false" => false,
        other => {
            return Err(crate::error::RunnerError::Parse {
                context: "podman inspect oom_killed",
                message: format!("expected 'true' or 'false', got {other:?}"),
            });
        },
    };
    match *status {
        "created" | "initialized" | "configured" => Ok(crate::spec::JobState::Pending),
        "running" | "stopping" | "paused" => Ok(crate::spec::JobState::Running),
        "exited" => {
            if exit_code == 0 && !oom_killed {
                Ok(crate::spec::JobState::Succeeded)
            } else {
                let reason = if oom_killed {
                    "OOMKilled".to_owned()
                } else {
                    format!("exited with status {exit_code}")
                };
                Ok(crate::spec::JobState::Failed { exit_code: Some(exit_code), reason })
            }
        },
        "stopped" | "removing" => Ok(crate::spec::JobState::Cancelled),
        other => Err(crate::error::RunnerError::Parse {
            context: "podman inspect status",
            message: format!("unknown container state {other:?}"),
        }),
    }
}

fn stderr_indicates_not_found(stderr: &str) -> bool {
    let lowered = stderr.to_ascii_lowercase();
    lowered.contains("no such container") || lowered.contains("no container with name")
}

fn stderr_indicates_already_exists(stderr: &str) -> bool {
    let lowered = stderr.to_ascii_lowercase();
    lowered.contains("already in use")
        || (lowered.contains("container name") && lowered.contains("already"))
}

#[async_trait::async_trait]
impl crate::spec::Runner for PodmanRunner {
    async fn submit(
        &self,
        spec: &crate::spec::RunSpec,
    ) -> Result<crate::spec::JobHandle, crate::error::RunnerError> {
        let args = build_podman_run_args(spec, &self.config)?;
        let handle = crate::spec::JobHandle::for_run(spec.run_id);

        let submit_guard = self.submit_lock.lock().await;
        let active = self.active_job_count().await?;
        let max_jobs = self.config.budget.max_concurrent_jobs.get();
        if active >= max_jobs {
            return Err(crate::error::RunnerError::CapacityExceeded { active, max: max_jobs });
        }

        tokio::fs::create_dir_all(&self.config.data_dir).await.map_err(|source| {
            crate::error::RunnerError::Io { context: "create podman data_dir", source }
        })?;

        let output = self
            .run_command(
                &args,
                MAX_CONTROL_OUTPUT_BYTES,
                MAX_CONTROL_OUTPUT_BYTES,
                "spawn podman job container",
            )
            .await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if stderr_indicates_already_exists(&stderr) {
                return Err(crate::error::RunnerError::AlreadyExists {
                    handle: handle.as_str().to_owned(),
                });
            }
            return Err(crate::error::RunnerError::Parse {
                context: "podman run",
                message: format!("podman run exited with {}: {stderr}", output.status),
            });
        }
        drop(submit_guard);
        Ok(handle)
    }

    async fn poll(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<crate::spec::JobState, crate::error::RunnerError> {
        let args = vec![
            "inspect".to_owned(),
            "--format".to_owned(),
            "{{.State.Status}}|{{.State.ExitCode}}|{{.State.OOMKilled}}".to_owned(),
            handle.as_str().to_owned(),
        ];
        let output = self
            .run_command(
                &args,
                MAX_INSPECT_OUTPUT_BYTES,
                MAX_CONTROL_OUTPUT_BYTES,
                "inspect podman job container",
            )
            .await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if stderr_indicates_not_found(&stderr) {
                return Err(crate::error::RunnerError::NotFound {
                    handle: handle.as_str().to_owned(),
                });
            }
            return Err(crate::error::RunnerError::Parse {
                context: "podman inspect",
                message: format!("podman inspect exited with {}: {stderr}", output.status),
            });
        }
        if output.stdout.len() > MAX_INSPECT_OUTPUT_BYTES {
            return Err(crate::error::RunnerError::Parse {
                context: "podman inspect",
                message: format!("podman inspect output exceeded {MAX_INSPECT_OUTPUT_BYTES} bytes"),
            });
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        parse_inspect_state(&stdout)
    }

    async fn cancel(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<(), crate::error::RunnerError> {
        let stop_args = vec![
            "stop".to_owned(),
            "--time".to_owned(),
            CANCEL_STOP_SECONDS.to_owned(),
            handle.as_str().to_owned(),
        ];
        let output = self
            .run_command(
                &stop_args,
                MAX_CONTROL_OUTPUT_BYTES,
                MAX_CONTROL_OUTPUT_BYTES,
                "stop podman job container",
            )
            .await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if stderr_indicates_not_found(&stderr) {
                return Err(crate::error::RunnerError::NotFound {
                    handle: handle.as_str().to_owned(),
                });
            }
            return Err(crate::error::RunnerError::Parse {
                context: "podman stop",
                message: format!("podman stop exited with {}: {stderr}", output.status),
            });
        }
        Ok(())
    }

    async fn read_logs(
        &self,
        handle: &crate::spec::JobHandle,
        offset: u64,
        max_bytes: usize,
    ) -> Result<crate::spec::LogChunk, crate::error::RunnerError> {
        let state = self.poll(handle).await?;
        let args = vec!["logs".to_owned(), handle.as_str().to_owned()];
        let output = self
            .run_command(
                &args,
                MAX_LOGS_OUTPUT_BYTES,
                MAX_LOGS_OUTPUT_BYTES,
                "read podman job logs",
            )
            .await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if stderr_indicates_not_found(&stderr) {
                return Err(crate::error::RunnerError::NotFound {
                    handle: handle.as_str().to_owned(),
                });
            }
            return Err(crate::error::RunnerError::Parse {
                context: "podman logs",
                message: format!("podman logs exited with {}: {stderr}", output.status),
            });
        }

        let mut combined = output.stdout;
        combined.truncate(MAX_LOGS_OUTPUT_BYTES);
        let remaining_cap = MAX_LOGS_OUTPUT_BYTES.saturating_sub(combined.len());
        let stderr_take = output.stderr.len().min(remaining_cap);
        combined.extend_from_slice(&output.stderr[..stderr_take]);
        let total_len = u64::try_from(combined.len()).unwrap_or(u64::MAX);
        let capped = max_bytes.min(crate::spec::LOG_READ_MAX_BYTES);

        if offset >= total_len || capped == 0 {
            return Ok(crate::spec::LogChunk {
                bytes: Vec::new(),
                next_offset: offset,
                complete: state.is_terminal() && offset >= total_len,
            });
        }

        let start = usize::try_from(offset).unwrap_or(combined.len());
        let end = start.saturating_add(capped).min(combined.len());
        let bytes = combined[start..end].to_vec();
        let next_offset = u64::try_from(end).unwrap_or(u64::MAX);
        assert!(next_offset >= offset);
        assert!(bytes.len() <= capped);
        let complete = state.is_terminal() && next_offset >= total_len;
        Ok(crate::spec::LogChunk { bytes, next_offset, complete })
    }
}

#[cfg(test)]
mod tests {
    fn sample_spec() -> crate::spec::RunSpec {
        let mut env = std::collections::BTreeMap::new();
        env.insert("RUST_BACKTRACE".to_owned(), "1".to_owned());
        crate::spec::RunSpec {
            run_id: uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_0123_4567_89ab),
            project_slug: "elo".to_owned(),
            target_name: "cbor_reader".to_owned(),
            kind: crate::spec::RunKind::Fuzz,
            image: "ghcr.io/lorenzolfm/elo-fuzz:main".to_owned(),
            command: vec!["/usr/local/bin/garimpo-job-run".to_owned(), "--".to_owned()],
            args: vec!["-max_total_time=60".to_owned()],
            env,
            commit_ref: "deadbeef".to_owned(),
            cpu_millicores: std::num::NonZeroU32::new(1_500).unwrap(),
            memory_mib: std::num::NonZeroU32::new(2_048).unwrap(),
            deadline_seconds: std::num::NonZeroU32::new(300).unwrap(),
            data_mount_path: "/data".to_owned(),
        }
    }

    #[test]
    fn podman_args_enforce_zero_network_and_hardened_sandbox_flags() {
        let spec = sample_spec();
        let config =
            crate::podman::PodmanRunnerConfig::new(std::path::PathBuf::from("/var/lib/garimpo"));
        let args = crate::podman::build_podman_run_args(&spec, &config).unwrap();

        assert_eq!(args[0], "run");
        assert!(args.contains(&"--network=none".to_owned()));
        assert!(args.contains(&"--read-only".to_owned()));
        assert!(args.contains(&"--cap-drop=ALL".to_owned()));
        assert!(args.contains(&"--security-opt=no-new-privileges:true".to_owned()));
        assert!(args.contains(&"--init".to_owned()));
        assert!(args.contains(&"--pids-limit=256".to_owned()));
        assert!(args.contains(&"--user=65532:65532".to_owned()));
        assert!(args.contains(&"--cpus=1.500".to_owned()));
        assert!(args.contains(&"--memory=2048m".to_owned()));
        assert!(args.contains(&"--memory-swap=2048m".to_owned()));
        assert!(args.contains(&"--timeout=300".to_owned()));
        assert!(args.contains(&"--tmpfs=/tmp:rw,noexec,nosuid,nodev,size=256m".to_owned()));
        assert!(args.contains(&"--volume=/var/lib/garimpo:/data:rw,nodev,nosuid".to_owned()));
        assert!(args.contains(&"--label=app=garimpo-job".to_owned()));
        assert!(args.contains(&"--label=app.kubernetes.io/managed-by=garimpo".to_owned()));
        assert!(args.contains(&"GARIMPO_KIND=fuzz".to_owned()));
        assert!(args.contains(&"GARIMPO_TIME_BUDGET_SECONDS=300".to_owned()));
        assert!(args.contains(&"GARIMPO_DATA_DIR=/data".to_owned()));
        assert!(args.contains(&"HOME=/tmp".to_owned()));
        assert!(args.contains(&"RUST_BACKTRACE=1".to_owned()));

        let entrypoint_pos = args.iter().position(|arg| arg == "--entrypoint").unwrap();
        assert_eq!(args[entrypoint_pos + 1], "/usr/local/bin/garimpo-job-run");
        let image_pos =
            args.iter().position(|arg| arg == "ghcr.io/lorenzolfm/elo-fuzz:main").unwrap();
        assert_eq!(args[image_pos - 1], "--");
        assert_eq!(&args[image_pos + 1..], &["--", "-max_total_time=60"]);
    }

    #[test]
    fn rejects_invalid_podman_config_and_parses_inspect_states() {
        let colon_dir = crate::podman::PodmanRunnerConfig::new(std::path::PathBuf::from("/a:b"));
        assert!(colon_dir.validate().is_err());

        let empty_dir = crate::podman::PodmanRunnerConfig::new(std::path::PathBuf::new());
        assert!(empty_dir.validate().is_err());

        assert_eq!(
            crate::podman::parse_inspect_state("created|0|false").unwrap(),
            crate::spec::JobState::Pending,
        );
        assert_eq!(
            crate::podman::parse_inspect_state("running|0|false").unwrap(),
            crate::spec::JobState::Running,
        );
        assert_eq!(
            crate::podman::parse_inspect_state("exited|0|false").unwrap(),
            crate::spec::JobState::Succeeded,
        );
        assert_eq!(
            crate::podman::parse_inspect_state("exited|137|true").unwrap(),
            crate::spec::JobState::Failed { exit_code: Some(137), reason: "OOMKilled".to_owned() },
        );
        assert_eq!(
            crate::podman::parse_inspect_state("stopped|0|false").unwrap(),
            crate::spec::JobState::Cancelled,
        );
        assert!(crate::podman::parse_inspect_state("bogus").is_err());
        assert!(crate::podman::parse_inspect_state("exited|0|maybe").is_err());

        let mut injected_image = sample_spec();
        injected_image.image = "--privileged".to_owned();
        let config =
            crate::podman::PodmanRunnerConfig::new(std::path::PathBuf::from("/var/lib/garimpo"));
        assert!(crate::podman::build_podman_run_args(&injected_image, &config).is_err());

        let mut injected_mount = sample_spec();
        injected_mount.data_mount_path = "/data:rw,z".to_owned();
        assert!(crate::podman::build_podman_run_args(&injected_mount, &config).is_err());
    }
}
