use tokio::io::AsyncReadExt as _;

pub const TERM_GRACE: std::time::Duration = std::time::Duration::from_secs(10);
pub const STDERR_TAIL_BYTES_MAX: usize = 64 * 1024;
const READ_BYTES: usize = 16 * 1024;
const READERS_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

const _: () = assert!(STDERR_TAIL_BYTES_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopCause {
    Cancelled,
    LeaseLost,
    Shutdown,
    TimedOut,
}

pub struct Stopper {
    shutdown: tokio_util::sync::CancellationToken,
    deadline: tokio::time::Instant,
    keeper: Option<tokio::task::JoinHandle<StopCause>>,
    cause: Option<StopCause>,
}

impl Stopper {
    pub const fn new(
        shutdown: tokio_util::sync::CancellationToken,
        deadline: tokio::time::Instant,
        keeper: tokio::task::JoinHandle<StopCause>,
    ) -> Self {
        Self { shutdown, deadline, keeper: Some(keeper), cause: None }
    }

    pub async fn wait(&mut self) -> StopCause {
        if let Some(cause) = self.cause {
            return cause;
        }
        let shutdown = &self.shutdown;
        let deadline = self.deadline;
        let keeper = &mut self.keeper;
        let cause = tokio::select! {
            () = shutdown.cancelled() => StopCause::Shutdown,
            () = tokio::time::sleep_until(deadline) => StopCause::TimedOut,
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
    Exited { status: std::process::ExitStatus, stderr_tail: Vec<u8> },
    SpawnFailed(std::io::Error),
    WaitFailed(std::io::Error),
    Stopped(StopCause),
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

fn push_bounded_tail(tail: &mut Vec<u8>, bytes: &[u8], cap: usize) {
    if cap == 0 || bytes.is_empty() {
        return;
    }
    if bytes.len() >= cap {
        tail.clear();
        tail.extend_from_slice(&bytes[bytes.len() - cap..]);
    } else {
        tail.extend_from_slice(bytes);
        if tail.len() > cap {
            let excess = tail.len() - cap;
            tail.drain(..excess);
        }
    }
    assert!(tail.len() <= cap);
}

async fn read_into(
    mut reader: impl tokio::io::AsyncRead + Unpin,
    stream: crate::upload::Stream,
    logs: crate::upload::Sender,
    masker: std::sync::Arc<crate::secrets::SecretMasker>,
    tail_cap: usize,
) -> Vec<u8> {
    let mut stream_masker = masker.new_stream();
    let mut buffer = zeroize::Zeroizing::new(vec![0_u8; READ_BYTES]);
    let mut tail = Vec::with_capacity(tail_cap.min(READ_BYTES));
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) => break,
            Ok(read) => {
                let redacted = stream_masker.push(&buffer[..read]);
                push_bounded_tail(&mut tail, &redacted, tail_cap);
                logs.send(stream, redacted).await;
            },
            Err(error) => {
                tracing::warn!(%error, "failed to read a job's output");
                break;
            },
        }
    }
    let final_bytes = stream_masker.finish();
    push_bounded_tail(&mut tail, &final_bytes, tail_cap);
    logs.send(stream, final_bytes).await;
    tail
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

pub async fn run(step: &Step<'_>, logs: &crate::upload::Sender, stopper: &mut Stopper) -> StepEnd {
    let Some((program, arguments)) = step.argv.split_first() else {
        unreachable!("a step has a program to run");
    };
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
        Err(error) => return StepEnd::SpawnFailed(error),
    };
    let group =
        child.id().and_then(|id| i32::try_from(id).ok()).and_then(rustix::process::Pid::from_raw);
    let Some(group) = group else {
        return StepEnd::WaitFailed(std::io::Error::other("the spawned job has no pid"));
    };
    let mut stdout_reader = child.stdout.take().map(|stdout| {
        tokio::spawn(read_into(stdout, step.stdout, logs.clone(), step.masker.clone(), 0))
    });
    let mut stderr_reader = child.stderr.take().map(|stderr| {
        tokio::spawn(read_into(
            stderr,
            step.stderr,
            logs.clone(),
            step.masker.clone(),
            STDERR_TAIL_BYTES_MAX,
        ))
    });
    let raw_end = tokio::select! {
        waited = child.wait() => match waited {
            Ok(status) => Ok(status),
            Err(error) => Err(StepEnd::WaitFailed(error)),
        },
        cause = stopper.wait() => {
            terminate(group, &mut child).await;
            Err(StepEnd::Stopped(cause))
        },
    };
    signal_group(group, rustix::process::Signal::KILL);
    let stderr_tail = if let Ok(tail) = tokio::time::timeout(READERS_WAIT, async {
        if let Some(handle) = stdout_reader.take() {
            drop(handle.await);
        }
        match stderr_reader.take() {
            Some(handle) => handle.await.unwrap_or_default(),
            None => Vec::new(),
        }
    })
    .await
    {
        tail
    } else {
        tracing::warn!("a job's output stayed open after its process group was killed");
        if let Some(handle) = stdout_reader.take() {
            handle.abort();
        }
        if let Some(handle) = stderr_reader.take() {
            handle.abort();
        }
        Vec::new()
    };
    match raw_end {
        Ok(status) => StepEnd::Exited { status, stderr_tail },
        Err(end) => end,
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn masks_a_secret_split_across_reads_of_a_step_output() {
        let secret = crate::secrets::SecretValue::new("ghs_SplitAcrossReads0123456789");
        let masker =
            std::sync::Arc::new(crate::secrets::SecretMasker::from_secrets([&secret]).unwrap());
        let argv = [
            "sh".to_owned(),
            "-c".to_owned(),
            "printf 'token ghs_SplitAcross'; sleep 0.2; printf 'Reads0123456789 done\\n'"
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
            tokio::time::Instant::now() + std::time::Duration::from_mins(1),
            tokio::spawn(std::future::pending()),
        );
        let end = crate::process::run(&step, &logs, &mut stopper).await;
        assert!(matches!(end, crate::process::StepEnd::Exited { status, .. } if status.success()));
        drop(logs);
        let mut log = Vec::new();
        while let Some((stream, bytes)) = receiver.recv().await {
            assert_eq!(stream, crate::upload::Stream::Stdout);
            log.extend_from_slice(&bytes);
        }
        assert_eq!(String::from_utf8(log).unwrap(), "token [REDACTED] done\n");
    }
}
