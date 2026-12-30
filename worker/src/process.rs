use tokio::io::AsyncReadExt as _;

pub const TERM_GRACE: std::time::Duration = std::time::Duration::from_secs(10);
pub const STDERR_TAIL_BYTES_MAX: usize = 64 * 1024;
const STDERR_TAIL_CAP: std::num::NonZeroUsize =
    match std::num::NonZeroUsize::new(STDERR_TAIL_BYTES_MAX) {
        Some(cap) => cap,
        None => unreachable!(),
    };
const READ_BYTES: usize = 16 * 1024;
const READERS_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

const _: () = assert!(STDERR_TAIL_CAP.get() == STDERR_TAIL_BYTES_MAX);
const _: () = assert!(!READERS_WAIT.is_zero());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopCause {
    Cancelled,
    LeaseLost,
    Shutdown,
    GateVetoed,
    TimedOut,
}

pub struct Stopper {
    shutdown: tokio_util::sync::CancellationToken,
    gate_cancel: Option<tokio_util::sync::CancellationToken>,
    limit: std::time::Duration,
    deadline: tokio::time::Instant,
    keeper: Option<tokio::task::JoinHandle<StopCause>>,
    cause: Option<StopCause>,
}

impl Stopper {
    pub fn new(
        shutdown: tokio_util::sync::CancellationToken,
        limit: std::time::Duration,
        keeper: tokio::task::JoinHandle<StopCause>,
    ) -> Self {
        let deadline = tokio::time::Instant::now() + limit;
        Self { shutdown, gate_cancel: None, limit, deadline, keeper: Some(keeper), cause: None }
    }

    #[must_use]
    pub fn with_gate_cancel(mut self, gate_cancel: tokio_util::sync::CancellationToken) -> Self {
        self.gate_cancel = Some(gate_cancel);
        self
    }

    #[must_use]
    pub const fn limit(&self) -> std::time::Duration {
        self.limit
    }

    pub fn tighten_limit(&mut self, limit: std::time::Duration) {
        let deadline = tokio::time::Instant::now() + limit;
        if deadline < self.deadline {
            self.limit = limit;
            self.deadline = deadline;
        }
    }

    pub fn restart_limit(&mut self, limit: std::time::Duration) {
        let deadline = tokio::time::Instant::now() + limit;
        assert!(deadline >= self.deadline);
        self.limit = limit;
        self.deadline = deadline;
    }

    #[must_use]
    pub fn is_shutdown(&self) -> bool {
        self.shutdown.is_cancelled() || self.cause == Some(StopCause::Shutdown)
    }

    #[must_use]
    pub fn is_gate_vetoed(&self) -> bool {
        self.gate_cancel.as_ref().is_some_and(tokio_util::sync::CancellationToken::is_cancelled)
            || self.cause == Some(StopCause::GateVetoed)
    }

    pub async fn check_stopped(&mut self) -> Option<StopCause> {
        if let Some(cause) = self.cause {
            return Some(cause);
        }
        tokio::select! {
            biased;
            cause = self.wait() => Some(cause),
            () = std::future::ready(()) => None,
        }
    }

    pub async fn wait(&mut self) -> StopCause {
        if let Some(cause) = self.cause {
            return cause;
        }
        let deadline = self.deadline;
        let cause = tokio::select! {
            cause = self.wait_past_deadline() => cause,
            () = tokio::time::sleep_until(deadline) => StopCause::TimedOut,
        };
        self.cause = Some(cause);
        cause
    }

    pub async fn wait_past_deadline(&mut self) -> StopCause {
        if let Some(cause) = self.cause
            && cause != StopCause::TimedOut
        {
            return cause;
        }
        let shutdown = &self.shutdown;
        let gate_cancel = self.gate_cancel.as_ref();
        let keeper = &mut self.keeper;
        let cause = tokio::select! {
            () = shutdown.cancelled() => StopCause::Shutdown,
            () = async {
                match gate_cancel {
                    Some(token) => token.cancelled().await,
                    None => std::future::pending().await,
                }
            } => StopCause::GateVetoed,
            joined = async {
                match keeper.as_mut() {
                    Some(handle) => handle.await,
                    None => std::future::pending().await,
                }
            } => {
                *keeper = None;
                match joined {
                    Ok(cause) => cause,
                    Err(error) => {
                        tracing::error!(%error, "the lease keeper died; the lease counts as lost");
                        StopCause::LeaseLost
                    },
                }
            },
        };
        assert_ne!(cause, StopCause::TimedOut, "only the deadline times a job out");
        self.cause = Some(cause);
        cause
    }
}

impl Drop for Stopper {
    fn drop(&mut self) {
        if let Some(keeper) = self.keeper.take() {
            keeper.abort();
        }
    }
}

#[derive(Debug)]
pub enum StepEnd {
    Exited {
        status: std::process::ExitStatus,
        stdout_tail: Vec<u8>,
        stderr_tail: Vec<u8>,
        fetch_failure: Option<crate::network_fetch::FetchFailure>,
    },
    SpawnFailed(std::io::Error),
    WaitFailed(std::io::Error),
    Stopped(StopCause),
}

#[derive(Debug)]
pub enum TimedStepEnd {
    Step(StepEnd),
    AttemptTimedOut { stderr_tail: Vec<u8> },
}

enum RawEnd {
    Exited(std::process::ExitStatus),
    WaitFailed(std::io::Error),
    Stopped(StopCause),
    AttemptTimedOut,
}

pub struct Step<'a> {
    pub argv: &'a [String],
    pub cwd: &'a std::path::Path,
    pub env: &'a [(String, String)],
    pub stdout: crate::upload::Stream,
    pub stderr: crate::upload::Stream,
    pub masker: &'a std::sync::Arc<crate::secrets::SecretMasker>,
}

pub(crate) fn signal_group(group: rustix::process::Pid, signal: rustix::process::Signal) {
    match rustix::process::kill_process_group(group, signal) {
        Ok(()) | Err(rustix::io::Errno::SRCH) => {},
        Err(error) => {
            let group = group.as_raw_nonzero().get();
            tracing::warn!(group, %error, "failed to signal a process group");
        },
    }
}

pub(crate) struct ProcessGroupGuard {
    group: Option<rustix::process::Pid>,
    _tracked: crate::local_work::TrackedChild,
}

impl ProcessGroupGuard {
    pub(crate) fn from_child(child: &tokio::process::Child) -> Self {
        let group = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(rustix::process::Pid::from_raw);
        assert!(group.is_some(), "a new process group has a positive pid");
        Self { group, _tracked: crate::local_work::TrackedChild::from_child(child) }
    }

    pub(crate) fn kill_now(&mut self) {
        if let Some(group) = self.group.take() {
            signal_group(group, rustix::process::Signal::KILL);
        }
    }
}

impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        self.kill_now();
    }
}

pub(crate) fn push_bounded_tail(tail: &mut Vec<u8>, bytes: &[u8], cap: std::num::NonZeroUsize) {
    let limit = cap.get();
    assert!(tail.len() <= limit, "tail buffer exceeded its bound before push");
    if bytes.is_empty() {
        return;
    }
    if bytes.len() >= limit {
        tail.clear();
        tail.extend_from_slice(&bytes[bytes.len() - limit..]);
    } else {
        let keep = limit - bytes.len();
        if tail.len() > keep {
            let excess = tail.len() - keep;
            tail.drain(..excess);
        }
        tail.extend_from_slice(bytes);
    }
    assert!(tail.len() <= limit, "tail buffer exceeded its bound after push");
}

#[derive(Default)]
struct ReadTimes {
    pending: std::collections::VecDeque<(usize, std::time::SystemTime)>,
    masked: Vec<(usize, std::time::SystemTime)>,
}

impl ReadTimes {
    fn output_len(&self) -> usize {
        self.masked.last().map_or(0, |&(end, _)| end)
    }

    fn consume(&mut self, mut bytes: usize, redacted: bool) {
        while bytes > 0 {
            let (remaining, at) = self
                .pending
                .front_mut()
                .unwrap_or_else(|| unreachable!("output comes from a read"));
            let take = bytes.min(*remaining);
            assert!(take > 0);
            let at = *at;
            *remaining -= take;
            if *remaining == 0 {
                self.pending.pop_front();
            }
            if !redacted {
                self.extend(take, at);
            }
            bytes -= take;
        }
    }

    fn extend(&mut self, len: usize, at: std::time::SystemTime) {
        assert!(len > 0);
        let end = self.output_len() + len;
        match self.masked.last_mut() {
            Some((last, time)) if *time == at => *last = end,
            _ => self.masked.push((end, at)),
        }
    }

    fn replaced(&mut self, offset: usize, raw_len: usize) {
        assert!(offset >= self.output_len());
        assert!(raw_len > 0);
        self.consume(offset - self.output_len(), false);
        self.extend(crate::secrets::REDACTED_BYTES.len(), self.pending[0].1);
        self.consume(raw_len, true);
    }

    async fn send(
        &mut self,
        logs: &crate::upload::Sender,
        stream: crate::upload::Stream,
        data: Vec<u8>,
    ) {
        assert!(data.len() >= self.output_len());
        self.consume(data.len() - self.output_len(), false);
        assert_eq!(self.output_len(), data.len());
        if let [(_, at)] = self.masked[..] {
            self.masked.clear();
            logs.send_at(stream, data, at).await;
            return;
        }
        let mut start = 0;
        for (end, at) in self.masked.drain(..) {
            logs.send_at(stream, data[start..end].to_vec(), at).await;
            start = end;
        }
    }
}

type SharedFetchScanner =
    std::sync::Arc<std::sync::Mutex<Option<crate::network_fetch::StderrScanner>>>;

fn push_to_fetch_scanner(scanner: Option<&SharedFetchScanner>, bytes: &[u8]) {
    if let Some(shared) = scanner
        && let Some(scanner) =
            shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut()
    {
        scanner.push(bytes);
    }
}

async fn read_into(
    mut reader: impl tokio::io::AsyncRead + Unpin,
    stream: crate::upload::Stream,
    logs: crate::upload::Sender,
    masker: std::sync::Arc<crate::secrets::SecretMasker>,
    tail_cap: Option<std::num::NonZeroUsize>,
    observed_drvs: Option<std::sync::Arc<std::sync::Mutex<crate::daemon_observer::ObservedDrvSet>>>,
    fetch_scanner: Option<SharedFetchScanner>,
) -> Vec<u8> {
    let mut stream_masker = masker.new_stream();
    let mut times = ReadTimes::default();
    let mut buffer = zeroize::Zeroizing::new(vec![0_u8; READ_BYTES]);
    let mut tail =
        tail_cap.map_or_else(Vec::new, |cap| Vec::with_capacity(cap.get().min(READ_BYTES)));
    let mut drv_scanner = observed_drvs.map(crate::daemon_observer::StderrDrvLineScanner::new);
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) => break,
            Ok(read) => {
                times.pending.push_back((read, crate::upload::receipt_time()));
                let redacted = stream_masker
                    .push_tracking(&buffer[..read], |offset, len| times.replaced(offset, len));
                if let Some(scanner) = drv_scanner.as_mut() {
                    scanner.push(&redacted);
                }
                push_to_fetch_scanner(fetch_scanner.as_ref(), &redacted);
                if let Some(cap) = tail_cap {
                    push_bounded_tail(&mut tail, &redacted, cap);
                }
                times.send(&logs, stream, redacted).await;
            },
            Err(error) => {
                tracing::warn!(%error, "failed to read a job's output");
                break;
            },
        }
    }
    let final_bytes = stream_masker.finish_tracking(|offset, len| times.replaced(offset, len));
    if let Some(scanner) = drv_scanner.as_mut() {
        scanner.push(&final_bytes);
        scanner.finish();
    }
    push_to_fetch_scanner(fetch_scanner.as_ref(), &final_bytes);
    if let Some(cap) = tail_cap {
        push_bounded_tail(&mut tail, &final_bytes, cap);
    }
    times.send(&logs, stream, final_bytes).await;
    assert!(times.pending.is_empty());
    assert!(tail.len() <= tail_cap.map_or(0, std::num::NonZeroUsize::get));
    tail
}

async fn drain_readers(
    mut stdout_reader: Option<tokio::task::JoinHandle<Vec<u8>>>,
    mut stderr_reader: Option<tokio::task::JoinHandle<Vec<u8>>>,
    wait: std::time::Duration,
) -> (Vec<u8>, Vec<u8>) {
    assert!(!wait.is_zero(), "reader drain timeout must be positive");
    let mut stdout_done = stdout_reader.is_none();
    let mut stderr_done = stderr_reader.is_none();
    let mut stdout_tail = Vec::new();
    let mut stderr_tail = Vec::new();
    let timed_out = tokio::time::timeout(wait, async {
        let wait_stdout = async {
            if let Some(handle) = stdout_reader.as_mut() {
                match handle.await {
                    Ok(tail) => stdout_tail = tail,
                    Err(error) => tracing::warn!(%error, "stdout reader task failed"),
                }
                stdout_done = true;
            }
        };
        let wait_stderr = async {
            if let Some(handle) = stderr_reader.as_mut() {
                match handle.await {
                    Ok(tail) => stderr_tail = tail,
                    Err(error) => tracing::warn!(%error, "stderr reader task failed"),
                }
                stderr_done = true;
            }
        };
        tokio::join!(wait_stdout, wait_stderr);
    })
    .await
    .is_err();
    if timed_out {
        tracing::warn!("a job's output stayed open after its process group was killed");
        if !stdout_done && let Some(handle) = stdout_reader.take() {
            handle.abort();
        }
        if !stderr_done && let Some(handle) = stderr_reader.take() {
            handle.abort();
        }
    }
    (stdout_tail, stderr_tail)
}

async fn terminate(group: rustix::process::Pid, child: &mut tokio::process::Child) {
    signal_group(group, rustix::process::Signal::TERM);
    match tokio::time::timeout(TERM_GRACE, child.wait()).await {
        Ok(Ok(_)) => {},
        Ok(Err(error)) => tracing::warn!(%error, "failed to wait for a terminated job"),
        Err(_) => {
            signal_group(group, rustix::process::Signal::KILL);
            if let Err(error) = child.wait().await {
                tracing::warn!(%error, "failed to wait for a killed job");
            }
        },
    }
}

async fn run_inner(
    step: &Step<'_>,
    logs: &crate::upload::Sender,
    stopper: &mut Stopper,
    timeout: Option<std::time::Duration>,
    measure: Option<crate::resources::MeasureTarget>,
) -> (TimedStepEnd, Option<crate::resources::MeasuredResources>) {
    if let Some(limit) = timeout {
        assert!(!limit.is_zero(), "step attempt timeout must be positive");
    }
    let Some((program, arguments)) = step.argv.split_first() else {
        unreachable!("a step has a program to run");
    };
    let mut tracked = crate::local_work::TrackedChild::empty();
    let spawned = tokio::process::Command::new(program)
        .args(arguments)
        .current_dir(step.cwd)
        .env_clear()
        .envs(step.env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => return (TimedStepEnd::Step(StepEnd::SpawnFailed(error)), None),
    };
    tracked.track_child(&child);
    let child_pid = child.id();
    let group =
        child_pid.and_then(|id| i32::try_from(id).ok()).and_then(rustix::process::Pid::from_raw);
    let Some(group) = group else {
        return (
            TimedStepEnd::Step(StepEnd::WaitFailed(std::io::Error::other(
                "the spawned job has no pid",
            ))),
            None,
        );
    };
    let observed_drvs = measure.as_ref().and_then(crate::resources::MeasureTarget::observed_drvs);
    let uses_remote_observer =
        measure.as_ref().is_some_and(crate::resources::MeasureTarget::uses_remote_observer);
    let sampler = measure
        .zip(child_pid)
        .map(|(target, pid)| crate::resources::ResourceSampler::start(pid, target));
    let fetch_scanner: SharedFetchScanner = std::sync::Arc::new(std::sync::Mutex::new(Some(
        crate::network_fetch::StderrScanner::new(),
    )));
    let stdout_reader = child.stdout.take().map(|stdout| {
        tokio::spawn(read_into(
            stdout,
            step.stdout,
            logs.clone(),
            step.masker.clone(),
            Some(STDERR_TAIL_CAP),
            None,
            None,
        ))
    });
    let stderr_reader = child.stderr.take().map(|stderr| {
        tokio::spawn(read_into(
            stderr,
            step.stderr,
            logs.clone(),
            step.masker.clone(),
            Some(STDERR_TAIL_CAP),
            observed_drvs,
            Some(std::sync::Arc::clone(&fetch_scanner)),
        ))
    });
    let attempt_deadline = timeout.map(|limit| tokio::time::Instant::now() + limit);
    let raw_end = tokio::select! {
        biased;
        cause = stopper.wait() => {
            terminate(group, &mut child).await;
            RawEnd::Stopped(cause)
        },
        () = async {
            match attempt_deadline {
                Some(deadline) => tokio::time::sleep_until(deadline).await,
                None => std::future::pending().await,
            }
        } => {
            terminate(group, &mut child).await;
            RawEnd::AttemptTimedOut
        },
        waited = child.wait() => match waited {
            Ok(status) if !status.success() && stopper.is_shutdown() => {
                RawEnd::Stopped(StopCause::Shutdown)
            },
            Ok(status) if !status.success() && stopper.is_gate_vetoed() => {
                RawEnd::Stopped(StopCause::GateVetoed)
            },
            Ok(status) => RawEnd::Exited(status),
            Err(error) => RawEnd::WaitFailed(error),
        },
    };
    let (stdout_tail, stderr_tail, measured) = if uses_remote_observer {
        signal_group(group, rustix::process::Signal::KILL);
        let (stdout_tail, stderr_tail) =
            drain_readers(stdout_reader, stderr_reader, READERS_WAIT).await;
        let measured = match sampler {
            Some(sampler) => Some(sampler.finish().await),
            None => None,
        };
        (stdout_tail, stderr_tail, measured)
    } else {
        let measured = match sampler {
            Some(sampler) => Some(sampler.finish().await),
            None => None,
        };
        signal_group(group, rustix::process::Signal::KILL);
        let (stdout_tail, stderr_tail) =
            drain_readers(stdout_reader, stderr_reader, READERS_WAIT).await;
        (stdout_tail, stderr_tail, measured)
    };
    let end = match raw_end {
        RawEnd::Exited(status) => {
            let scanner =
                fetch_scanner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            let fetch_failure = scanner
                .filter(|_| status.code().is_some_and(|code| code != 0))
                .and_then(crate::network_fetch::StderrScanner::finish);
            TimedStepEnd::Step(StepEnd::Exited { status, stdout_tail, stderr_tail, fetch_failure })
        },
        RawEnd::WaitFailed(error) => TimedStepEnd::Step(StepEnd::WaitFailed(error)),
        RawEnd::Stopped(cause) => TimedStepEnd::Step(StepEnd::Stopped(cause)),
        RawEnd::AttemptTimedOut => match stopper.check_stopped().await {
            Some(cause) => TimedStepEnd::Step(StepEnd::Stopped(cause)),
            None => TimedStepEnd::AttemptTimedOut { stderr_tail },
        },
    };
    (end, measured)
}

pub async fn run(step: &Step<'_>, logs: &crate::upload::Sender, stopper: &mut Stopper) -> StepEnd {
    match run_inner(step, logs, stopper, None, None).await.0 {
        TimedStepEnd::Step(end) => end,
        TimedStepEnd::AttemptTimedOut { .. } => {
            unreachable!("run without timeout cannot produce AttemptTimedOut")
        },
    }
}

pub async fn run_measured(
    step: &Step<'_>,
    logs: &crate::upload::Sender,
    stopper: &mut Stopper,
    target: crate::resources::MeasureTarget,
) -> (StepEnd, Option<crate::resources::MeasuredResources>) {
    let (end, measured) = run_inner(step, logs, stopper, None, Some(target)).await;
    match end {
        TimedStepEnd::Step(end) => (end, measured),
        TimedStepEnd::AttemptTimedOut { .. } => {
            unreachable!("run_measured without timeout cannot produce AttemptTimedOut")
        },
    }
}

pub async fn run_with_timeout(
    step: &Step<'_>,
    logs: &crate::upload::Sender,
    stopper: &mut Stopper,
    timeout: std::time::Duration,
) -> TimedStepEnd {
    assert!(!timeout.is_zero(), "run_with_timeout requires a positive timeout");
    run_inner(step, logs, stopper, Some(timeout), None).await.0
}

#[derive(Debug)]
pub(crate) struct PipedChild {
    pub(crate) child: tokio::process::Child,
    pub(crate) stdout: tokio::process::ChildStdout,
    pub(crate) stderr: tokio::process::ChildStderr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProcessGroup {
    Inherit,
    New,
}

pub(crate) fn spawn_scrubbed_piped<I, S>(
    program: &str,
    args: I,
    current_dir: Option<&std::path::Path>,
    env: &crate::secrets::ScrubbedEnv,
    process_group: ProcessGroup,
) -> Result<PipedChild, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    assert!(env.vars().contains_key("PATH"), "scrubbed env must define PATH");
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = current_dir {
        command.current_dir(dir);
    }
    if process_group == ProcessGroup::New {
        command.process_group(0);
    }
    env.apply_to_tokio_command(&mut command);

    let mut child =
        command.spawn().map_err(|error| format!("failed to spawn {program}: {error}"))?;
    assert!(child.id().is_some(), "newly spawned child must have a pid");
    let Some(stdout) = child.stdout.take() else {
        unreachable!("spawn_scrubbed_piped configured piped stdout");
    };
    let Some(stderr) = child.stderr.take() else {
        unreachable!("spawn_scrubbed_piped configured piped stderr");
    };
    Ok(PipedChild { child, stdout, stderr })
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn step_log_preserves_read_times_while_masking_a_split_secret() {
        let secret = crate::secrets::SecretValue::new("ghs_SplitAcrossReads0123456789");
        let masker =
            std::sync::Arc::new(crate::secrets::SecretMasker::from_secrets([&secret]).unwrap());
        let argv = [
            "sh".to_owned(),
            "-c".to_owned(),
            "printf 'first\\ntoken ghs_SplitAcross'; sleep 0.6; printf 'Reads0123456789\\nlast\\n'"
                .to_owned(),
        ];
        let step = crate::process::Step {
            argv: &argv,
            cwd: std::path::Path::new("/"),
            env: &[("PATH".to_owned(), crate::secrets::WorkerRuntimeEnv::from_host_minimal().path)],
            stdout: crate::upload::Stream::Stdout,
            stderr: crate::upload::Stream::Stderr,
            masker: &masker,
        };
        let (logs, mut receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let end = crate::process::run(&step, &logs, &mut stopper).await;
        assert!(matches!(end, crate::process::StepEnd::Exited { status, .. } if status.success()));
        drop(logs);
        let mut log = Vec::new();
        let mut times = Vec::new();
        while let Some((stream, bytes, at)) = receiver.recv().await {
            assert_eq!(stream, crate::upload::Stream::Stdout);
            times.push(at);
            log.extend_from_slice(&bytes);
        }
        assert_eq!(String::from_utf8(log).unwrap(), "first\ntoken [REDACTED]\nlast\n");
        let delay = times.last().unwrap().duration_since(times[0]).unwrap();
        assert!(delay >= std::time::Duration::from_millis(500));
    }

    #[tokio::test]
    async fn spawn_scrubbed_piped_runs_with_scrubbed_env_and_formats_spawn_error() {
        use tokio::io::AsyncReadExt as _;

        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let scrubbed = crate::secrets::ScrubbedEnv::build(
            &runtime,
            std::path::Path::new("/tmp"),
            std::path::Path::new("/tmp"),
            &std::collections::BTreeMap::new(),
            &[],
            false,
        );
        let crate::process::PipedChild { mut child, mut stdout, mut stderr } =
            crate::process::spawn_scrubbed_piped(
                "sh",
                ["-c", "printf 'ok:%s' \"$GARIMPO\"; printf 'err' >&2"],
                Some(std::path::Path::new("/")),
                &scrubbed,
                crate::process::ProcessGroup::Inherit,
            )
            .unwrap();
        let mut out = String::new();
        let mut err = String::new();
        stdout.read_to_string(&mut out).await.unwrap();
        stderr.read_to_string(&mut err).await.unwrap();
        let status = child.wait().await.unwrap();
        assert!(status.success());
        assert_eq!(out, "ok:true");
        assert_eq!(err, "err");

        let spawn_err = crate::process::spawn_scrubbed_piped(
            "/nonexistent/garimpo-binary",
            std::iter::empty::<&str>(),
            None,
            &scrubbed,
            crate::process::ProcessGroup::Inherit,
        )
        .unwrap_err();
        assert!(
            spawn_err.starts_with("failed to spawn /nonexistent/garimpo-binary: "),
            "unexpected error: {spawn_err}"
        );
    }

    #[tokio::test]
    async fn spawn_scrubbed_piped_places_child_in_new_process_group_when_requested() {
        use tokio::io::AsyncReadExt as _;

        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let scrubbed = crate::secrets::ScrubbedEnv::build(
            &runtime,
            std::path::Path::new("/tmp"),
            std::path::Path::new("/tmp"),
            &std::collections::BTreeMap::new(),
            &[],
            false,
        );
        let crate::process::PipedChild { mut child, mut stdout, stderr: _ } =
            crate::process::spawn_scrubbed_piped(
                "sh",
                ["-c", "printf ready; exec sleep 60"],
                None,
                &scrubbed,
                crate::process::ProcessGroup::New,
            )
            .unwrap();
        let mut ready = [0_u8; 5];
        stdout.read_exact(&mut ready).await.unwrap();
        assert_eq!(&ready, b"ready");
        let child_pid_raw = i32::try_from(child.id().unwrap()).unwrap();
        let child_pid = rustix::process::Pid::from_raw(child_pid_raw).unwrap();
        let child_group = rustix::process::getpgid(Some(child_pid)).unwrap();
        let parent_group = rustix::process::getpgid(None).unwrap();
        assert_eq!(child_group, child_pid);
        assert_ne!(child_group, parent_group);
        child.kill().await.unwrap();
        let _ = child.wait().await.unwrap();
    }

    #[test]
    fn push_bounded_tail_keeps_most_recent_bytes_within_cap() {
        let cap = std::num::NonZeroUsize::new(8).unwrap();
        let mut tail = Vec::new();
        crate::process::push_bounded_tail(&mut tail, b"", cap);
        assert_eq!(tail, b"");
        crate::process::push_bounded_tail(&mut tail, b"abcd", cap);
        assert_eq!(tail, b"abcd");
        crate::process::push_bounded_tail(&mut tail, b"efgh", cap);
        assert_eq!(tail, b"abcdefgh");
        crate::process::push_bounded_tail(&mut tail, b"ij", cap);
        assert_eq!(tail, b"cdefghij");
        crate::process::push_bounded_tail(&mut tail, b"0123456789", cap);
        assert_eq!(tail, b"23456789");
    }

    #[tokio::test]
    async fn drain_readers_aborts_stuck_stdout_and_preserves_finished_stderr_tail() {
        let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
        let stdout_handle = tokio::spawn(async move {
            let _guard = done_tx;
            std::future::pending::<Vec<u8>>().await
        });
        let stderr_handle = tokio::spawn(async { b"error: Nix daemon disconnected".to_vec() });
        let (stdout_tail, stderr_tail) = crate::process::drain_readers(
            Some(stdout_handle),
            Some(stderr_handle),
            std::time::Duration::from_millis(50),
        )
        .await;
        assert_eq!(stdout_tail, b"");
        assert_eq!(stderr_tail, b"error: Nix daemon disconnected");
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(200), done_rx)
                .await
                .unwrap()
                .is_err(),
            "stuck stdout reader task must be aborted on timeout"
        );
    }

    #[tokio::test]
    async fn run_reports_shutdown_instead_of_exit_when_shutdown_is_already_cancelled() {
        let masker = std::sync::Arc::new(crate::secrets::SecretMasker::empty());
        let argv = ["false".to_owned()];
        let step = crate::process::Step {
            argv: &argv,
            cwd: std::path::Path::new("/"),
            env: &[("PATH".to_owned(), crate::secrets::WorkerRuntimeEnv::from_host_minimal().path)],
            stdout: crate::upload::Stream::Stdout,
            stderr: crate::upload::Stream::Stderr,
            masker: &masker,
        };
        let (logs, _receiver) = crate::upload::channel();
        let shutdown = tokio_util::sync::CancellationToken::new();
        shutdown.cancel();
        let mut stopper = crate::process::Stopper::new(
            shutdown,
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let end = crate::process::run(&step, &logs, &mut stopper).await;
        assert!(matches!(
            end,
            crate::process::StepEnd::Stopped(crate::process::StopCause::Shutdown)
        ));
    }

    #[tokio::test]
    async fn run_with_timeout_aborts_hung_child_and_honors_stopper_first() {
        let masker = std::sync::Arc::new(crate::secrets::SecretMasker::empty());
        let argv = ["sh".to_owned(), "-c".to_owned(), "sleep 30".to_owned()];
        let env = [("PATH".to_owned(), crate::secrets::WorkerRuntimeEnv::from_host_minimal().path)];
        let step = crate::process::Step {
            argv: &argv,
            cwd: std::path::Path::new("/"),
            env: &env,
            stdout: crate::upload::Stream::Stdout,
            stderr: crate::upload::Stream::Stderr,
            masker: &masker,
        };
        let (logs, _receiver) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let started = tokio::time::Instant::now();
        let end = crate::process::run_with_timeout(
            &step,
            &logs,
            &mut stopper,
            std::time::Duration::from_millis(100),
        )
        .await;
        assert!(matches!(end, crate::process::TimedStepEnd::AttemptTimedOut { .. }));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));

        let shutdown = tokio_util::sync::CancellationToken::new();
        shutdown.cancel();
        let mut cancelled_stopper = crate::process::Stopper::new(
            shutdown,
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let cancelled_end = crate::process::run_with_timeout(
            &step,
            &logs,
            &mut cancelled_stopper,
            std::time::Duration::from_secs(30),
        )
        .await;
        assert!(matches!(
            cancelled_end,
            crate::process::TimedStepEnd::Step(crate::process::StepEnd::Stopped(
                crate::process::StopCause::Shutdown
            ))
        ));
    }

    #[tokio::test]
    async fn run_with_timeout_reports_stopper_if_job_stops_while_terminating_attempt() {
        let masker = std::sync::Arc::new(crate::secrets::SecretMasker::empty());
        let argv = [
            "sh".to_owned(),
            "-c".to_owned(),
            "trap 'sleep 0.3; exit 0' TERM; sleep 30 & wait".to_owned(),
        ];
        let env = [("PATH".to_owned(), crate::secrets::WorkerRuntimeEnv::from_host_minimal().path)];
        let step = crate::process::Step {
            argv: &argv,
            cwd: std::path::Path::new("/"),
            env: &env,
            stdout: crate::upload::Stream::Stdout,
            stderr: crate::upload::Stream::Stderr,
            masker: &masker,
        };
        let (logs, _receiver) = crate::upload::channel();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let shutdown_trigger = shutdown.clone();
        let mut stopper = crate::process::Stopper::new(
            shutdown,
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let trigger = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            shutdown_trigger.cancel();
        });
        let end = crate::process::run_with_timeout(
            &step,
            &logs,
            &mut stopper,
            std::time::Duration::from_millis(80),
        )
        .await;
        trigger.await.unwrap();
        assert!(matches!(
            end,
            crate::process::TimedStepEnd::Step(crate::process::StepEnd::Stopped(
                crate::process::StopCause::Shutdown
            ))
        ));
    }

    #[tokio::test]
    async fn run_measured_with_absent_stalled_or_garbage_observer_leaves_job_unaffected() {
        use tokio::io::AsyncWriteExt as _;

        let id = uuid::Uuid::new_v4().as_simple().to_string();
        let dir = std::env::temp_dir().join(format!("pm-obs-{}", &id[..10]));
        std::fs::create_dir_all(&dir).unwrap();
        let drv = "/nix/store/11111111111111111111111111111111-fault-test.drv";
        let script = format!("printf \"building '{drv}'...\\n\" >&2; exit 0");
        let argv = ["sh".to_owned(), "-c".to_owned(), script];
        let env = [("PATH".to_owned(), crate::secrets::WorkerRuntimeEnv::from_host_minimal().path)];
        let masker = std::sync::Arc::new(crate::secrets::SecretMasker::empty());
        let step = crate::process::Step {
            argv: &argv,
            cwd: std::path::Path::new("/"),
            env: &env,
            stdout: crate::upload::Stream::Stdout,
            stderr: crate::upload::Stream::Stderr,
            masker: &masker,
        };

        let missing_sock = dir.join("missing.sock");
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let (end, measured) = crate::process::run_measured(
            &step,
            &logs,
            &mut stopper,
            crate::resources::MeasureTarget::NixBuildObserver(
                crate::daemon_observer::NixBuildObserverTarget::new(missing_sock, drv.to_owned()),
            ),
        )
        .await;
        assert!(matches!(end, crate::process::StepEnd::Exited { status, .. } if status.success()));
        let measured = measured.unwrap();
        assert_eq!(measured.peak_memory_mib, None);
        assert_eq!(measured.cpu_time_ms, None);
        assert_eq!(measured.cpu_cores_millicores, None);
        assert!(measured.wall_time_ms.is_some());

        let garbage_sock = dir.join("garbage.sock");
        let garbage_listener = tokio::net::UnixListener::bind(&garbage_sock).unwrap();
        let garbage_stop = tokio_util::sync::CancellationToken::new();
        let garbage_stop_bg = garbage_stop.clone();
        let garbage_task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = garbage_stop_bg.cancelled() => break,
                    accepted = garbage_listener.accept() => {
                        if let Ok((mut conn, _)) = accepted {
                            let _ = conn.write_all(b"{{{nonsense\n").await;
                        }
                    },
                }
            }
        });
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let (end, measured) = crate::process::run_measured(
            &step,
            &logs,
            &mut stopper,
            crate::resources::MeasureTarget::NixBuildObserver(
                crate::daemon_observer::NixBuildObserverTarget::new(garbage_sock, drv.to_owned()),
            ),
        )
        .await;
        garbage_stop.cancel();
        let _ = garbage_task.await;
        assert!(matches!(end, crate::process::StepEnd::Exited { status, .. } if status.success()));
        let measured = measured.unwrap();
        assert_eq!(measured.peak_memory_mib, None);
        assert_eq!(measured.cpu_time_ms, None);
        assert_eq!(measured.cpu_cores_millicores, None);
        assert!(measured.wall_time_ms.is_some());

        let stall_sock = dir.join("stall.sock");
        let stall_listener = tokio::net::UnixListener::bind(&stall_sock).unwrap();
        let stall_stop = tokio_util::sync::CancellationToken::new();
        let stall_stop_bg = stall_stop.clone();
        let stall_task = tokio::spawn(async move {
            let mut held = Vec::new();
            loop {
                tokio::select! {
                    () = stall_stop_bg.cancelled() => break,
                    accepted = stall_listener.accept() => {
                        if let Ok((conn, _)) = accepted {
                            held.push(conn);
                        }
                    },
                }
            }
            drop(held);
        });
        let (logs, _rx) = crate::upload::channel();
        let mut stopper = crate::process::Stopper::new(
            tokio_util::sync::CancellationToken::new(),
            std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let started = std::time::Instant::now();
        let (end, measured) = crate::process::run_measured(
            &step,
            &logs,
            &mut stopper,
            crate::resources::MeasureTarget::NixBuildObserver(
                crate::daemon_observer::NixBuildObserverTarget::new(stall_sock, drv.to_owned()),
            ),
        )
        .await;
        let elapsed = started.elapsed();
        stall_stop.cancel();
        let _ = stall_task.await;
        assert!(matches!(end, crate::process::StepEnd::Exited { status, .. } if status.success()));
        let measured = measured.unwrap();
        assert_eq!(measured.peak_memory_mib, None);
        assert_eq!(measured.cpu_time_ms, None);
        assert_eq!(measured.cpu_cores_millicores, None);
        assert!(measured.wall_time_ms.is_some());
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "stalled observer must not delay a fast build; elapsed={elapsed:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
