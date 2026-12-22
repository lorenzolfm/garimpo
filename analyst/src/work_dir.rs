const ATTEMPTS_MAX: usize = 16;
const NONCE_BYTES: usize = 16;

#[derive(Debug)]
pub struct WorkRoot {
    path: std::path::PathBuf,
    _lock: std::fs::File,
}

impl WorkRoot {
    pub fn open(path: std::path::PathBuf) -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt as _;
        use std::os::unix::fs::PermissionsExt as _;

        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&path)?;
        if !std::fs::symlink_metadata(&path)?.file_type().is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotADirectory,
                "it is a symlink, not a folder",
            ));
        }
        let lock = std::fs::File::open(&path)?;
        match lock.try_lock() {
            Ok(()) => {},
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::ResourceBusy,
                    "another garimpo-analyst is using it",
                ));
            },
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
        if lock.metadata()?.permissions().mode() & 0o077 != 0 {
            tracing::warn!(path = %path.display(), "others could access the work root");
            lock.set_permissions(std::fs::Permissions::from_mode(0o700))?;
        }
        remove_stale_entries(&path)?;
        Ok(Self { path, _lock: lock })
    }
}

fn remove_stale_entries(root: &std::path::Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        let removed = if entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(error) = removed {
            tracing::warn!(path = %path.display(), %error, "failed to remove a stale work entry");
        }
    }
    Ok(())
}

pub(crate) struct WorkDir(std::path::PathBuf);

impl WorkDir {
    pub(crate) fn new(root: &WorkRoot) -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt as _;

        for _ in 0..ATTEMPTS_MAX {
            let mut nonce = [0_u8; NONCE_BYTES];
            getrandom::fill(&mut nonce).map_err(|error| {
                std::io::Error::other(format!("random work folder name: {error}"))
            })?;
            let path = root.path.join(format!("{:032x}", u128::from_le_bytes(nonce)));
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
            let name = format!("analyst-work-dir-{label}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            drop(std::fs::remove_dir_all(&path));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn open(&self) -> std::io::Result<crate::work_dir::WorkRoot> {
            crate::work_dir::WorkRoot::open(self.work())
        }

        fn work(&self) -> std::path::PathBuf {
            self.0.join("work")
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    fn mode(path: &std::path::Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_work_dir_is_private_random_and_removed_on_drop() {
        let temp = TempRoot::new("private");
        let root = temp.open().unwrap();
        let first = crate::work_dir::WorkDir::new(&root).unwrap();
        let second = crate::work_dir::WorkDir::new(&root).unwrap();

        assert_eq!(mode(&temp.work()), 0o700);
        assert_ne!(first.path(), second.path());
        for dir in [&first, &second] {
            assert_eq!(dir.path().parent(), Some(temp.work().as_path()));
            assert_eq!(mode(dir.path()), 0o700);
            let name = dir.path().file_name().unwrap().to_str().unwrap();
            assert_eq!(name.len(), 32);
            assert!(name.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')));
        }

        let first_path = first.path().to_owned();
        std::fs::write(first_path.join("leftover"), b"x").unwrap();
        drop(first);
        assert!(!first_path.exists());
        assert!(second.path().exists());
    }

    #[test]
    fn a_loose_work_root_is_tightened() {
        let temp = TempRoot::new("loose");
        std::fs::create_dir(temp.work()).unwrap();
        std::fs::set_permissions(temp.work(), std::fs::Permissions::from_mode(0o755)).unwrap();
        let _root = temp.open().unwrap();
        assert_eq!(mode(&temp.work()), 0o700);
    }

    #[test]
    fn a_work_root_that_is_not_a_folder_is_refused() {
        let temp = TempRoot::new("symlink");
        let target = temp.0.join("target");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("kept"), b"x").unwrap();
        std::os::unix::fs::symlink(&target, temp.work()).unwrap();
        assert_eq!(temp.open().unwrap_err().kind(), std::io::ErrorKind::NotADirectory);
        assert!(target.join("kept").exists());

        std::fs::remove_file(temp.work()).unwrap();
        std::fs::write(temp.work(), b"x").unwrap();
        assert!(temp.open().is_err());
    }

    #[test]
    fn opening_removes_stale_entries_without_following_links() {
        let temp = TempRoot::new("stale");
        let kept = temp.0.join("kept");
        std::fs::create_dir(&kept).unwrap();
        std::fs::write(kept.join("file"), b"x").unwrap();
        std::fs::create_dir_all(temp.work().join("folder/nested")).unwrap();
        std::fs::write(temp.work().join("file"), b"x").unwrap();
        std::os::unix::fs::symlink(&kept, temp.work().join("link")).unwrap();

        let _root = temp.open().unwrap();
        assert_eq!(std::fs::read_dir(temp.work()).unwrap().count(), 0);
        assert!(kept.join("file").exists());
    }

    #[test]
    fn a_second_runner_cannot_remove_a_live_work_dir() {
        let temp = TempRoot::new("busy");
        let root = temp.open().unwrap();
        let live = crate::work_dir::WorkDir::new(&root).unwrap();
        assert_eq!(temp.open().unwrap_err().kind(), std::io::ErrorKind::ResourceBusy);
        assert!(live.path().exists());

        drop(live);
        drop(root);
        temp.open().unwrap();
    }
}
