use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;

pub(crate) const TERMINATE_GRACE: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Debug)]
pub(crate) struct Finished {
    pub(crate) status: std::process::ExitStatus,
    pub(crate) stdout: Vec<u8>,
}

#[derive(Debug)]
pub(crate) enum End {
    Finished(Finished),
    NotStarted(std::io::Error),
    TooMuchOutput,
    Broken(std::io::Error),
    Cancelled,
}

struct Group(rustix::process::Pid);

impl Group {
    fn signal(&self, signal: rustix::process::Signal) {
        match rustix::process::kill_process_group(self.0, signal) {
            Ok(()) | Err(rustix::io::Errno::SRCH) => {},
            Err(error) => tracing::warn!(%error, "failed to signal a harness"),
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.signal(rustix::process::Signal::KILL);
    }
}

async fn talk(
    child: &mut tokio::process::Child,
    stdin: &[u8],
    stdout_bytes_max: u64,
) -> std::io::Result<Option<Finished>> {
    let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
        unreachable!("both pipes are asked for at the spawn");
    };
    let write = async move {
        match to.write_all(stdin).await {
            Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error),
            Ok(()) | Err(_) => Ok(()),
        }
    };
    let read = async move {
        let mut stdout = Vec::new();
        from.take(stdout_bytes_max + 1).read_to_end(&mut stdout).await?;
        Ok(stdout)
    };
    let ((), stdout) = tokio::try_join!(write, read)?;
    if u64::try_from(stdout.len()).is_ok_and(|length| length > stdout_bytes_max) {
        return Ok(None);
    }
    Ok(Some(Finished { status: child.wait().await?, stdout }))
}

pub(crate) async fn run(
    command: &mut tokio::process::Command,
    stdin: &[u8],
    stdout_bytes_max: u64,
    cancel: &tokio_util::sync::CancellationToken,
) -> End {
    assert!(stdout_bytes_max > 0);
    let spawned = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .kill_on_drop(true)
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => return End::NotStarted(error),
    };
    let pid = child
        .id()
        .and_then(|pid| i32::try_from(pid).ok())
        .and_then(rustix::process::Pid::from_raw)
        .unwrap_or_else(|| unreachable!("a child not yet waited for has a pid"));
    let group = Group(pid);
    let talked = tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        talked = talk(&mut child, stdin, stdout_bytes_max) => Some(talked),
    };
    match talked {
        Some(Ok(Some(finished))) => End::Finished(finished),
        Some(Ok(None)) => End::TooMuchOutput,
        Some(Err(error)) => End::Broken(error),
        None => {
            group.signal(rustix::process::Signal::TERM);
            if tokio::time::timeout(TERMINATE_GRACE, child.wait()).await.is_err() {
                tracing::warn!("a harness didn't stop in time, so it is killed");
            }
            End::Cancelled
        },
    }
}

pub(crate) struct WorkDir(std::path::PathBuf);

impl WorkDir {
    pub(crate) fn new() -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt as _;
        static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let count = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("garimpo-analyst-{}-{count}", std::process::id());
        let path = std::env::temp_dir().join(name);
        match std::fs::remove_dir_all(&path) {
            Ok(()) => {},
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(error),
        }
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(path = %self.0.display(), %error, "failed to remove a work folder");
        }
    }
}
