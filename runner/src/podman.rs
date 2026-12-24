pub const DEFAULT_PODMAN_BINARY: &str = "podman";
pub const DEFAULT_PIDS_LIMIT: std::num::NonZeroU32 = crate::spec::nonzero_u32(256);
pub const DEFAULT_MUTATION_PIDS_LIMIT: std::num::NonZeroU32 = crate::spec::nonzero_u32(4_096);
pub const FINISHED_CONTAINER_KEPT: &str = "48h";
pub const CANCEL_STOP_SECONDS: &str = "10";

const MAX_ACTIVE_CONTAINERS_OUTPUT_BYTES: usize = 65_536;
const MAX_INSPECT_OUTPUT_BYTES: usize = 4_096;
const MAX_CONTROL_OUTPUT_BYTES: usize = 65_536;
const MAX_LOGS_OUTPUT_BYTES: usize = crate::spec::LOG_READ_MAX_BYTES * 2;
const SIGKILL_EXIT_CODE: i32 = 137;
const PODMAN_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

const _: () = assert!(MAX_ACTIVE_CONTAINERS_OUTPUT_BYTES > 0);
const _: () = assert!(MAX_INSPECT_OUTPUT_BYTES > 0);
const _: () = assert!(MAX_CONTROL_OUTPUT_BYTES > 0);
const _: () = assert!(MAX_LOGS_OUTPUT_BYTES >= crate::spec::LOG_READ_MAX_BYTES);

const fn default_mutation_pids_limit() -> std::num::NonZeroU32 {
    DEFAULT_MUTATION_PIDS_LIMIT
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct PodmanRunnerConfig {
    pub binary: std::path::PathBuf,
    pub data_dir: std::path::PathBuf,
    pub run_as_user: std::num::NonZeroU32,
    pub run_as_group: std::num::NonZeroU32,
    pub tmp_size_limit_mib: std::num::NonZeroU32,
    #[serde(default = "crate::spec::mutation_tmp_limit")]
    pub mutation_tmp_size_limit_mib: std::num::NonZeroU32,
    pub pids_limit: std::num::NonZeroU32,
    #[serde(default = "default_mutation_pids_limit")]
    pub mutation_pids_limit: std::num::NonZeroU32,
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
            mutation_tmp_size_limit_mib: crate::spec::mutation_tmp_limit(),
            tmp_size_limit_mib: crate::k8s_manifest::DEFAULT_TMP_SIZE_LIMIT_MIB,
            pids_limit: DEFAULT_PIDS_LIMIT,
            mutation_pids_limit: DEFAULT_MUTATION_PIDS_LIMIT,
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

fn run_directories(spec: &crate::spec::RunSpec) -> Vec<String> {
    let project = format!("projects/{}", spec.project_slug);
    let mut directories = vec![format!("{project}/reports/{}", spec.run_id)];
    match spec.kind {
        crate::spec::RunKind::Fuzz => {
            directories.push(format!("{project}/corpus/{}", spec.target_name));
            directories.push(format!("{project}/crashes/{}", spec.run_id));
        },
        crate::spec::RunKind::Mutation => {},
    }
    directories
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
    let tmp_limit = match spec.kind {
        crate::spec::RunKind::Fuzz => config.tmp_size_limit_mib.get(),
        crate::spec::RunKind::Mutation => {
            config.mutation_tmp_size_limit_mib.max(spec.memory_mib).get()
        },
    };
    let pids_limit = match spec.kind {
        crate::spec::RunKind::Fuzz => config.pids_limit.get(),
        crate::spec::RunKind::Mutation => config.mutation_pids_limit.get(),
    };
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
            format!("--tmpfs=/tmp:rw,noexec,nosuid,nodev,mode=1777,size={tmp_limit}m")
        },
        crate::spec::RunKind::Mutation => {
            format!("--tmpfs=/tmp:rw,exec,nosuid,nodev,mode=1777,size={tmp_limit}m")
        },
    };
    let timeout = u64::from(spec.deadline_seconds.get())
        + match spec.kind {
            crate::spec::RunKind::Fuzz => 0,
            crate::spec::RunKind::Mutation => PODMAN_COMMAND_TIMEOUT.as_secs(),
        };
    let mut args = vec![
        "run".to_owned(),
        "--detach".to_owned(),
        "--name".to_owned(),
        handle.as_str().to_owned(),
        "--pull=never".to_owned(),
        "--log-driver=k8s-file".to_owned(),
        "--network=none".to_owned(),
        "--read-only".to_owned(),
        "--cap-drop=ALL".to_owned(),
        "--security-opt=no-new-privileges:true".to_owned(),
        "--init".to_owned(),
        format!("--timeout={timeout}"),
        format!("--pids-limit={pids_limit}"),
        format!("--userns=keep-id:uid={uid},gid={gid}"),
        format!("--user={uid}:{gid}"),
        format!("--cpus={cpus}"),
        format!("--memory={memory}"),
        format!("--memory-swap={memory}"),
        tmpfs_opts,
    ];
    if spec.kind == crate::spec::RunKind::Fuzz {
        args.push("--cgroup-conf=memory.oom.group=1".to_owned());
    }
    for directory in run_directories(spec) {
        args.push(format!(
            "--volume={data_dir_str}/{directory}:{data_mount}/{directory}:rw,nodev,nosuid"
        ));
    }

    for (key, value) in crate::k8s_manifest::canonical_job_labels(spec) {
        args.push(format!("--label={key}={value}"));
    }
    args.push(format!(
        "--annotation={}={}",
        crate::k8s_manifest::COMMIT_REF_ANNOTATION,
        spec.commit_ref,
    ));

    for (key, value) in crate::spec::build_runtime_env(
        spec,
        crate::spec::RuntimeEnvPaths {
            home: "/tmp".to_owned(),
            tmp_dir: "/tmp".to_owned(),
            data_dir: data_mount.to_owned(),
        },
    ) {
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

const STREAM_READ_CHUNK_BYTES: usize = 16_384;

#[derive(Clone, Debug, Eq, PartialEq)]
enum StreamOutcome {
    Running,
    Completed,
    Capped,
    NotFound,
    ParseError(String),
    IoError { kind: std::io::ErrorKind, message: String },
}

impl StreamOutcome {
    const fn is_finished(&self) -> bool {
        !matches!(self, Self::Running)
    }

    fn to_error(&self, handle: &crate::spec::JobHandle) -> Option<crate::error::RunnerError> {
        match self {
            Self::Running | Self::Completed | Self::Capped => None,
            Self::NotFound => {
                Some(crate::error::RunnerError::NotFound { handle: handle.as_str().to_owned() })
            },
            Self::ParseError(message) => Some(crate::error::RunnerError::Parse {
                context: "podman logs",
                message: message.clone(),
            }),
            Self::IoError { kind, message } => Some(crate::error::RunnerError::Io {
                context: "read podman job logs",
                source: std::io::Error::new(*kind, message.clone()),
            }),
        }
    }
}

struct ActiveLogStreamState {
    buffer: Vec<u8>,
    promoted: Option<bytes::Bytes>,
    terminal: bool,
    outcome: StreamOutcome,
}

impl ActiveLogStreamState {
    fn new() -> Self {
        Self {
            buffer: Vec::new(),
            promoted: None,
            terminal: false,
            outcome: StreamOutcome::Running,
        }
    }

    fn current_bytes(&self) -> &[u8] {
        self.promoted.as_deref().unwrap_or(self.buffer.as_slice())
    }

    fn promote_bytes(&mut self) -> bytes::Bytes {
        if let Some(promoted) = self.promoted.as_ref() {
            return promoted.clone();
        }
        let payload = bytes::Bytes::from(std::mem::take(&mut self.buffer));
        self.promoted = Some(payload.clone());
        payload
    }
}

struct ActiveLogStream {
    state: std::sync::Arc<std::sync::Mutex<ActiveLogStreamState>>,
    done_rx: tokio::sync::watch::Receiver<bool>,
    abort_handle: tokio::task::AbortHandle,
}

impl ActiveLogStream {
    fn spawn(
        binary: &std::path::Path,
        handle: &crate::spec::JobHandle,
    ) -> Result<Self, crate::error::RunnerError> {
        let context = "read podman job logs";
        let io = |source| crate::error::RunnerError::Io { context, source };
        let (reader, writer) = std::io::pipe().map_err(io)?;
        let child = tokio::process::Command::new(binary)
            .args(["logs", "--follow", handle.as_str()])
            .stdin(std::process::Stdio::null())
            .stderr(writer.try_clone().map_err(io)?)
            .stdout(writer)
            .kill_on_drop(true)
            .spawn()
            .map_err(io)?;
        let reader = tokio::net::unix::pipe::Receiver::from_owned_fd(reader.into()).map_err(io)?;
        let state = std::sync::Arc::new(std::sync::Mutex::new(ActiveLogStreamState::new()));
        let (done_tx, done_rx) = tokio::sync::watch::channel(false);
        let task_state = std::sync::Arc::clone(&state);
        let task = tokio::spawn(run_log_stream_reader(child, reader, task_state, done_tx));
        Ok(Self { state, done_rx, abort_handle: task.abort_handle() })
    }

    fn mark_terminal(&self) {
        let mut guard = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.terminal = true;
    }

    fn abort(&self) {
        self.abort_handle.abort();
    }

    async fn wait_finished(
        &self,
        timeout: std::time::Duration,
    ) -> Result<bool, crate::error::RunnerError> {
        let mut rx = self.done_rx.clone();
        match tokio::time::timeout(timeout, rx.wait_for(|done| *done)).await {
            Ok(Ok(_done)) => Ok(true),
            Ok(Err(_closed)) => Ok(false),
            Err(_elapsed) => Err(command_timed_out("read podman job logs")),
        }
    }
}

impl Drop for ActiveLogStream {
    fn drop(&mut self) {
        self.abort_handle.abort();
    }
}

impl std::fmt::Debug for ActiveLogStream {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let guard = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        formatter
            .debug_struct("ActiveLogStream")
            .field("buffered_bytes", &guard.current_bytes().len())
            .field("terminal", &guard.terminal)
            .field("outcome", &guard.outcome)
            .finish_non_exhaustive()
    }
}

fn finish_stream_outcome(
    state: &std::sync::Mutex<ActiveLogStreamState>,
    done_tx: &tokio::sync::watch::Sender<bool>,
    outcome: StreamOutcome,
) {
    {
        let mut guard = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.outcome = outcome;
    }
    done_tx.send_modify(|done| *done = true);
}

async fn run_log_stream_reader(
    mut child: tokio::process::Child,
    mut reader: tokio::net::unix::pipe::Receiver,
    state: std::sync::Arc<std::sync::Mutex<ActiveLogStreamState>>,
    done_tx: tokio::sync::watch::Sender<bool>,
) {
    use tokio::io::AsyncReadExt as _;

    let mut chunk = [0_u8; STREAM_READ_CHUNK_BYTES];
    loop {
        let remaining = {
            let guard = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            MAX_LOGS_OUTPUT_BYTES.saturating_sub(guard.buffer.len())
        };
        if remaining == 0 {
            drop(reader);
            drop(child);
            finish_stream_outcome(&state, &done_tx, StreamOutcome::Capped);
            return;
        }
        let to_read = chunk.len().min(remaining);
        match reader.read(&mut chunk[..to_read]).await {
            Ok(0) => break,
            Ok(read) => {
                let mut guard = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let room = MAX_LOGS_OUTPUT_BYTES.saturating_sub(guard.buffer.len());
                let take = read.min(room);
                guard.buffer.extend_from_slice(&chunk[..take]);
            },
            Err(error) => {
                finish_stream_outcome(
                    &state,
                    &done_tx,
                    StreamOutcome::IoError { kind: error.kind(), message: error.to_string() },
                );
                return;
            },
        }
    }
    drop(reader);
    match child.wait().await {
        Ok(status) if status.success() => {
            finish_stream_outcome(&state, &done_tx, StreamOutcome::Completed);
        },
        Ok(status) => {
            let text = {
                let guard = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                String::from_utf8_lossy(&guard.buffer).trim().to_owned()
            };
            let outcome = if stderr_indicates_not_found(&text) {
                StreamOutcome::NotFound
            } else {
                StreamOutcome::ParseError(format!("podman logs exited with {status}: {text}"))
            };
            finish_stream_outcome(&state, &done_tx, outcome);
        },
        Err(error) => {
            finish_stream_outcome(
                &state,
                &done_tx,
                StreamOutcome::IoError { kind: error.kind(), message: error.to_string() },
            );
        },
    }
}

type ActiveLogStreamMap =
    std::collections::HashMap<crate::spec::JobHandle, std::sync::Arc<ActiveLogStream>>;

#[derive(Clone, Debug)]
pub struct PodmanRunner {
    config: PodmanRunnerConfig,
    submit_lock: std::sync::Arc<tokio::sync::Mutex<()>>,
    log_cache: crate::log_cache::TerminalLogCache,
    active_streams: std::sync::Arc<std::sync::Mutex<ActiveLogStreamMap>>,
}

impl PodmanRunner {
    pub fn new(config: PodmanRunnerConfig) -> Result<Self, crate::error::RunnerError> {
        config.validate()?;
        Ok(Self {
            config,
            submit_lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            log_cache: crate::log_cache::TerminalLogCache::new(),
            active_streams: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashMap::new(),
            )),
        })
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

        tokio::time::timeout(PODMAN_COMMAND_TIMEOUT, read_bounded)
            .await
            .map_err(|_elapsed| command_timed_out(context))?
    }

    async fn read_merged_logs(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<Vec<u8>, crate::error::RunnerError> {
        use tokio::io::AsyncReadExt as _;

        let context = "read podman job logs";
        let io = |source| crate::error::RunnerError::Io { context, source };
        let (reader, writer) = std::io::pipe().map_err(io)?;
        let mut child = tokio::process::Command::new(&self.config.binary)
            .args(["logs", handle.as_str()])
            .stdin(std::process::Stdio::null())
            .stderr(writer.try_clone().map_err(io)?)
            .stdout(writer)
            .kill_on_drop(true)
            .spawn()
            .map_err(io)?;
        let reader = tokio::net::unix::pipe::Receiver::from_owned_fd(reader.into()).map_err(io)?;
        let cap = u64::try_from(MAX_LOGS_OUTPUT_BYTES.saturating_add(1)).unwrap_or(u64::MAX);
        let read = async move {
            let mut output = Vec::new();
            let mut reader = reader.take(cap);
            reader.read_to_end(&mut output).await.map_err(io)?;
            drop(reader);
            let status = child.wait().await.map_err(io)?;
            Ok::<_, crate::error::RunnerError>((status, output))
        };
        let (status, mut output) = tokio::time::timeout(PODMAN_COMMAND_TIMEOUT, read)
            .await
            .map_err(|_elapsed| command_timed_out(context))??;
        if output.len() > MAX_LOGS_OUTPUT_BYTES {
            output.truncate(MAX_LOGS_OUTPUT_BYTES);
        } else if !status.success() {
            let text = String::from_utf8_lossy(&output).trim().to_owned();
            if stderr_indicates_not_found(&text) {
                return Err(crate::error::RunnerError::NotFound {
                    handle: handle.as_str().to_owned(),
                });
            }
            return Err(crate::error::RunnerError::Parse {
                context: "podman logs",
                message: format!("podman logs exited with {status}: {text}"),
            });
        }
        Ok(output)
    }

    async fn remove_old_containers(&self) {
        let args = [
            "container",
            "prune",
            "--force",
            &format!(
                "--filter=label={}={}",
                crate::k8s_manifest::APP_LABEL,
                crate::k8s_manifest::APP_JOB_VALUE,
            ),
            &format!("--filter=until={FINISHED_CONTAINER_KEPT}"),
        ]
        .map(str::to_owned);
        let context = "remove finished podman jobs";
        match self
            .run_command(&args, MAX_CONTROL_OUTPUT_BYTES, MAX_CONTROL_OUTPUT_BYTES, context)
            .await
        {
            Ok(output) if output.status.success() => {},
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                tracing::warn!(status = %output.status, %stderr, "podman container prune failed");
            },
            Err(error) => tracing::warn!(%error, "podman container prune failed"),
        }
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

    fn get_active_stream(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Option<std::sync::Arc<ActiveLogStream>> {
        let guard = self.active_streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.get(handle).cloned()
    }

    fn get_or_spawn_active_stream(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<std::sync::Arc<ActiveLogStream>, crate::error::RunnerError> {
        let mut guard =
            self.active_streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = guard.get(handle) {
            return Ok(std::sync::Arc::clone(existing));
        }
        let stream = std::sync::Arc::new(ActiveLogStream::spawn(&self.config.binary, handle)?);
        let previous = guard.insert(handle.clone(), std::sync::Arc::clone(&stream));
        assert!(previous.is_none());
        Ok(stream)
    }

    fn remove_active_stream_if_same(
        &self,
        handle: &crate::spec::JobHandle,
        stream: &std::sync::Arc<ActiveLogStream>,
    ) {
        let mut guard =
            self.active_streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let should_remove =
            guard.get(handle).is_some_and(|entry| std::sync::Arc::ptr_eq(entry, stream));
        if should_remove {
            drop(guard.remove(handle));
        }
    }

    fn abort_active_stream(&self, handle: &crate::spec::JobHandle) {
        let removed = {
            let mut guard =
                self.active_streams.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.remove(handle)
        };
        if let Some(stream) = removed {
            stream.abort();
        }
    }

    fn mark_active_stream_terminal(&self, handle: &crate::spec::JobHandle) {
        if let Some(stream) = self.get_active_stream(handle) {
            stream.mark_terminal();
        }
    }

    fn promote_stream_to_cache(
        &self,
        handle: &crate::spec::JobHandle,
        stream: &std::sync::Arc<ActiveLogStream>,
        payload: &bytes::Bytes,
    ) {
        self.log_cache.insert(handle.clone(), payload.clone());
        self.remove_active_stream_if_same(handle, stream);
    }

    async fn read_from_active_stream(
        &self,
        handle: &crate::spec::JobHandle,
        stream: &std::sync::Arc<ActiveLogStream>,
        offset: u64,
        max_bytes: usize,
    ) -> Result<crate::spec::LogChunk, crate::error::RunnerError> {
        enum Decision {
            Slice(crate::spec::LogChunk),
            Promote(bytes::Bytes),
            Error(crate::error::RunnerError),
            WaitTerminalEof,
            CheckEarlyEof,
        }

        let decision = {
            let mut guard = stream.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(error) = guard.outcome.to_error(handle) {
                Decision::Error(error)
            } else {
                let bytes = guard.current_bytes();
                let total_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                if offset < total_len {
                    if guard.terminal && guard.outcome.is_finished() {
                        Decision::Promote(guard.promote_bytes())
                    } else {
                        Decision::Slice(crate::spec::slice_log_buffer(
                            bytes, offset, max_bytes, false,
                        ))
                    }
                } else if guard.terminal {
                    if guard.outcome.is_finished() {
                        Decision::Promote(guard.promote_bytes())
                    } else {
                        Decision::WaitTerminalEof
                    }
                } else if guard.outcome == StreamOutcome::Completed {
                    Decision::CheckEarlyEof
                } else {
                    Decision::Slice(crate::spec::LogChunk {
                        bytes: Vec::new(),
                        next_offset: offset,
                        complete: false,
                    })
                }
            }
        };

        match decision {
            Decision::Slice(chunk) => Ok(chunk),
            Decision::Error(error) => {
                self.remove_active_stream_if_same(handle, stream);
                Err(error)
            },
            Decision::Promote(payload) => {
                self.promote_stream_to_cache(handle, stream, &payload);
                Ok(crate::spec::slice_log_buffer(&payload, offset, max_bytes, true))
            },
            Decision::WaitTerminalEof => {
                let finished = match stream.wait_finished(PODMAN_COMMAND_TIMEOUT).await {
                    Ok(finished) => finished,
                    Err(timeout) => {
                        self.remove_active_stream_if_same(handle, stream);
                        stream.abort();
                        return Err(timeout);
                    },
                };
                if !finished {
                    let chunk = {
                        let guard =
                            stream.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        crate::spec::slice_log_buffer(
                            guard.current_bytes(),
                            offset,
                            max_bytes,
                            false,
                        )
                    };
                    self.remove_active_stream_if_same(handle, stream);
                    return Ok(chunk);
                }
                let result = {
                    let mut guard =
                        stream.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(error) = guard.outcome.to_error(handle) {
                        Err(error)
                    } else {
                        Ok(guard.promote_bytes())
                    }
                };
                match result {
                    Ok(payload) => {
                        self.promote_stream_to_cache(handle, stream, &payload);
                        Ok(crate::spec::slice_log_buffer(&payload, offset, max_bytes, true))
                    },
                    Err(error) => {
                        self.remove_active_stream_if_same(handle, stream);
                        Err(error)
                    },
                }
            },
            Decision::CheckEarlyEof => {
                let state = crate::spec::Runner::poll(self, handle).await?;
                if state.is_terminal() {
                    let payload = {
                        let mut guard =
                            stream.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        guard.terminal = true;
                        guard.promote_bytes()
                    };
                    self.promote_stream_to_cache(handle, stream, &payload);
                    return Ok(crate::spec::slice_log_buffer(&payload, offset, max_bytes, true));
                }
                self.remove_active_stream_if_same(handle, stream);
                let payload = self.read_merged_logs(handle).await?;
                Ok(crate::spec::slice_log_buffer(&payload, offset, max_bytes, false))
            },
        }
    }
}

fn command_timed_out(context: &'static str) -> crate::error::RunnerError {
    crate::error::RunnerError::Io {
        context,
        source: std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("podman command timed out after {PODMAN_COMMAND_TIMEOUT:?}"),
        ),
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
        "exited" | "stopped" => {
            if exit_code == 0 {
                Ok(crate::spec::JobState::Succeeded)
            } else {
                let reason = if oom_killed && exit_code == SIGKILL_EXIT_CODE {
                    "OOMKilled".to_owned()
                } else {
                    format!("exited with status {exit_code}")
                };
                Ok(crate::spec::JobState::Failed { exit_code: Some(exit_code), reason })
            }
        },
        "removing" => Ok(crate::spec::JobState::Cancelled),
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

fn stderr_indicates_missing_image(stderr: &str) -> bool {
    let lowered = stderr.to_ascii_lowercase();
    lowered.contains("image not known") || lowered.contains("no such image")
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

        for directory in run_directories(spec) {
            tokio::fs::create_dir_all(self.config.data_dir.join(directory)).await.map_err(
                |source| crate::error::RunnerError::Io {
                    context: "create podman data_dir",
                    source,
                },
            )?;
        }
        self.remove_old_containers().await;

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
            if stderr_indicates_missing_image(&stderr) {
                return Err(crate::error::RunnerError::MissingImage { image: spec.image.clone() });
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
        let state = parse_inspect_state(&stdout)?;
        if state.is_terminal() {
            self.mark_active_stream_terminal(handle);
        }
        Ok(state)
    }

    async fn cancel(
        &self,
        handle: &crate::spec::JobHandle,
    ) -> Result<(), crate::error::RunnerError> {
        self.abort_active_stream(handle);
        self.log_cache.evict(handle);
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
        if let Some(cached) = self.log_cache.get(handle) {
            return Ok(crate::spec::slice_log_buffer(&cached, offset, max_bytes, true));
        }

        if let Some(stream) = self.get_active_stream(handle) {
            return self.read_from_active_stream(handle, &stream, offset, max_bytes).await;
        }

        let state = self.poll(handle).await?;
        if state.is_terminal() {
            let payload = bytes::Bytes::from(self.read_merged_logs(handle).await?);
            self.log_cache.insert(handle.clone(), payload.clone());
            return Ok(crate::spec::slice_log_buffer(&payload, offset, max_bytes, true));
        }

        if let Some(cached) = self.log_cache.get(handle) {
            return Ok(crate::spec::slice_log_buffer(&cached, offset, max_bytes, true));
        }

        let stream = self.get_or_spawn_active_stream(handle)?;
        self.read_from_active_stream(handle, &stream, offset, max_bytes).await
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
            seed_corpus_dir: None,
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
        assert!(
            args.contains(&"--tmpfs=/tmp:rw,noexec,nosuid,nodev,mode=1777,size=256m".to_owned())
        );
        let volumes: Vec<&str> =
            args.iter().filter_map(|arg| arg.strip_prefix("--volume=")).collect();
        let run = spec.run_id;
        assert_eq!(
            volumes,
            [
                format!("projects/elo/reports/{run}"),
                "projects/elo/corpus/cbor_reader".to_owned(),
                format!("projects/elo/crashes/{run}"),
            ]
            .map(|dir| format!("/var/lib/garimpo/{dir}:/data/{dir}:rw,nodev,nosuid")),
        );
        assert!(args.contains(&"--pull=never".to_owned()));
        assert!(args.contains(&"--userns=keep-id:uid=65532,gid=65532".to_owned()));
        assert!(args.contains(&"--cgroup-conf=memory.oom.group=1".to_owned()));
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
    fn a_mutation_run_sees_only_its_report_and_may_fill_its_memory_with_builds() {
        let mut spec = sample_spec();
        spec.kind = crate::spec::RunKind::Mutation;
        spec.memory_mib = std::num::NonZeroU32::new(6_144).unwrap();
        let config =
            crate::podman::PodmanRunnerConfig::new(std::path::PathBuf::from("/var/lib/garimpo"));
        let args = crate::podman::build_podman_run_args(&spec, &config).unwrap();
        let volumes: Vec<&String> =
            args.iter().filter(|arg| arg.starts_with("--volume=")).collect();
        let report = format!("projects/elo/reports/{}", spec.run_id);
        assert_eq!(
            volumes,
            [&format!("--volume=/var/lib/garimpo/{report}:/data/{report}:rw,nodev,nosuid")],
        );
        assert!(args.contains(&"--pids-limit=4096".to_owned()));
        assert!(!args.iter().any(|arg| arg.contains("memory.oom.group")));
        assert!(
            args.contains(&"--tmpfs=/tmp:rw,exec,nosuid,nodev,mode=1777,size=6144m".to_owned())
        );
    }

    #[test]
    fn unanswered_podman_command_is_a_transient_error() {
        let error = crate::podman::command_timed_out("inspect podman job container");
        assert!(error.is_transient());
        assert_eq!(
            error.to_string(),
            "inspect podman job container: podman command timed out after 30s",
        );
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
        for ended in ["0|false", "2|false", "137|true"] {
            assert_eq!(
                crate::podman::parse_inspect_state(&format!("stopped|{ended}")).unwrap(),
                crate::podman::parse_inspect_state(&format!("exited|{ended}")).unwrap(),
                "a container that Podman hasn't cleaned up yet has already ended: {ended}",
            );
        }
        assert_eq!(
            crate::podman::parse_inspect_state("exited|2|true").unwrap(),
            crate::spec::JobState::Failed {
                exit_code: Some(2),
                reason: "exited with status 2".to_owned(),
            },
        );
        assert_eq!(
            crate::podman::parse_inspect_state("removing|0|false").unwrap(),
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
