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

const WORK_DIR_ATTEMPTS_MAX: usize = 16;
const WORK_DIR_NONCE_BYTES: usize = 16;

fn ensure_work_root(base_dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    use std::os::unix::fs::PermissionsExt as _;

    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(base_dir)?;
    let metadata = std::fs::symlink_metadata(base_dir)?;
    if !metadata.file_type().is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "work root is not a directory",
        ));
    }
    if metadata.permissions().mode() & 0o077 != 0 {
        tracing::warn!(path = %base_dir.display(), "others could access the work root");
        std::fs::set_permissions(base_dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub(crate) fn clean_work_root(base_dir: &std::path::Path) {
    let metadata = match std::fs::symlink_metadata(base_dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            tracing::warn!(path = %base_dir.display(), %error, "failed to inspect the work root");
            return;
        },
    };
    if !metadata.file_type().is_dir() {
        tracing::warn!(path = %base_dir.display(), "work root is not a directory");
        return;
    }
    let entries = match std::fs::read_dir(base_dir) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!(path = %base_dir.display(), %error, "failed to read the work root");
            return;
        },
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                tracing::warn!(path = %base_dir.display(), %error, "failed to list a work entry");
                continue;
            },
        };
        let path = entry.path();
        let removed = match entry.file_type() {
            Ok(kind) if kind.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(error) => Err(error),
        };
        if let Err(error) = removed {
            tracing::warn!(path = %path.display(), %error, "failed to remove a stale work entry");
        }
    }
}

pub(crate) struct WorkDir(std::path::PathBuf);

impl WorkDir {
    pub(crate) fn new(base_dir: &std::path::Path) -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt as _;

        ensure_work_root(base_dir)?;
        for _ in 0..WORK_DIR_ATTEMPTS_MAX {
            let mut nonce = [0_u8; WORK_DIR_NONCE_BYTES];
            getrandom::fill(&mut nonce).map_err(|error| {
                std::io::Error::other(format!("random work folder name: {error}"))
            })?;
            let name = format!("{:032x}", u128::from_le_bytes(nonce));
            let path = base_dir.join(name);
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "failed to make a unique work folder",
        ))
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

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    struct TempRoot(std::path::PathBuf);

    impl TempRoot {
        fn new(label: &str) -> Self {
            let mut nonce = [0_u8; 8];
            getrandom::fill(&mut nonce).unwrap();
            let suffix = u64::from_le_bytes(nonce);
            let path = std::env::temp_dir()
                .join(format!("analyst-process-{label}-{}-{suffix:016x}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    struct TempFile(std::path::PathBuf);

    impl Drop for TempFile {
        fn drop(&mut self) {
            drop(std::fs::remove_file(&self.0));
        }
    }

    #[test]
    fn work_dir_is_private_random_and_cleaned_up_on_drop() {
        let root = TempRoot::new("private");
        let work_root = root.0.join("work");
        let first = crate::process::WorkDir::new(&work_root).unwrap();
        let second = crate::process::WorkDir::new(&work_root).unwrap();

        assert_eq!(std::fs::metadata(&work_root).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(first.path().parent(), Some(work_root.as_path()));
        assert_eq!(second.path().parent(), Some(work_root.as_path()));
        assert_ne!(first.path(), second.path());

        for dir in [&first, &second] {
            let name = dir.path().file_name().unwrap().to_str().unwrap();
            assert_eq!(name.len(), 32);
            assert!(
                name.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            );
            assert_eq!(std::fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777, 0o700);
        }

        let first_path = first.path().to_owned();
        let second_path = second.path().to_owned();
        drop(first);
        assert!(!first_path.exists());
        assert!(second_path.exists());
        drop(second);
        assert!(!second_path.exists());
    }

    #[test]
    fn work_dir_tightens_base_permissions_and_refuses_symlinks() {
        let root = TempRoot::new("perms");
        let work_root = root.0.join("work");
        std::fs::create_dir_all(&work_root).unwrap();
        std::fs::set_permissions(&work_root, std::fs::Permissions::from_mode(0o755)).unwrap();

        let dir = crate::process::WorkDir::new(&work_root).unwrap();
        assert_eq!(std::fs::metadata(&work_root).unwrap().permissions().mode() & 0o777, 0o700);
        drop(dir);

        let target = root.0.join("target");
        std::fs::create_dir_all(&target).unwrap();
        let link = root.0.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let error = crate::process::WorkDir::new(&link).err().unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn work_dir_ignores_predicted_temp_dir_entry() {
        let root = TempRoot::new("predicted");
        let predicted =
            std::env::temp_dir().join(format!("garimpo-analyst-{}-0", std::process::id()));
        std::fs::write(&predicted, b"keep").unwrap();
        let _guard = TempFile(predicted.clone());

        let work_root = root.0.join("work");
        let dir = crate::process::WorkDir::new(&work_root).unwrap();
        assert_eq!(dir.path().parent(), Some(work_root.as_path()));
        assert_eq!(std::fs::read(&predicted).unwrap(), b"keep");
    }

    #[test]
    fn clean_work_root_removes_stale_entries() {
        let root = TempRoot::new("clean");
        let work_root = root.0.join("work");
        crate::process::clean_work_root(&work_root);

        let stale_dir = work_root.join("deadbeef");
        std::fs::create_dir_all(&stale_dir).unwrap();
        std::fs::write(stale_dir.join("leftover"), b"x").unwrap();
        let stale_file = work_root.join("stray");
        std::fs::write(&stale_file, b"y").unwrap();

        crate::process::clean_work_root(&work_root);
        assert!(work_root.is_dir());
        assert!(!stale_dir.exists());
        assert!(!stale_file.exists());
    }
}
