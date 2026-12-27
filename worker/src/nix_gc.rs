use tokio::io::AsyncReadExt as _;

pub const NIX_GC_COOLDOWN: std::time::Duration = std::time::Duration::from_mins(5);
pub(crate) const NIX_STORE: &str = "/nix/store";
const NIX_GC_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(10);
const NIX_GC_MIN_FREED_BYTES: u64 = 1024 * 1024 * 1024;
const NIX_GC_STDERR_CAPTURE_BYTES_MAX: usize = 4_096;

const _: () = assert!(!NIX_GC_COOLDOWN.is_zero());
const _: () = assert!(!NIX_GC_TIMEOUT.is_zero());
const _: () = assert!(NIX_GC_MIN_FREED_BYTES > 0);
const _: () = assert!(NIX_GC_STDERR_CAPTURE_BYTES_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NixGcConfig {
    pub trigger_disk_percent: u8,
    pub target_disk_percent: u8,
}

impl NixGcConfig {
    #[must_use]
    pub fn try_new(trigger_disk_percent: u8, target_disk_percent: u8) -> Option<Self> {
        if (2..=99).contains(&trigger_disk_percent)
            && (1..trigger_disk_percent).contains(&target_disk_percent)
        {
            Some(Self { trigger_disk_percent, target_disk_percent })
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskUsage {
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub used_percent: u8,
}

impl DiskUsage {
    #[must_use]
    pub fn from_counts(used_bytes: u64, available_bytes: u64) -> Self {
        let non_root_total = used_bytes.saturating_add(available_bytes);
        let used_percent = if non_root_total == 0 {
            100
        } else {
            let scaled = u128::from(used_bytes) * 100;
            let denom = u128::from(non_root_total);
            let rounded_up = scaled.div_ceil(denom);
            u8::try_from(rounded_up.min(100)).unwrap_or(100)
        };
        assert!(used_percent <= 100);
        Self { used_bytes, available_bytes, used_percent }
    }

    pub fn for_path(path: &std::path::Path) -> Result<Self, std::io::Error> {
        let stat = rustix::fs::statvfs(path)?;
        let frsize = stat.f_frsize;
        let total = stat.f_blocks.saturating_mul(frsize);
        let free = stat.f_bfree.saturating_mul(frsize);
        let used = total.saturating_sub(free);
        let available = stat.f_bavail.saturating_mul(frsize);
        Ok(Self::from_counts(used, available))
    }

    #[must_use]
    pub const fn available_mib(self) -> u64 {
        self.available_bytes / (1024 * 1024)
    }
}

#[must_use]
pub fn bytes_to_free(usage: DiskUsage, config: NixGcConfig) -> Option<u64> {
    assert!(config.target_disk_percent < config.trigger_disk_percent);
    if usage.used_percent < config.trigger_disk_percent {
        return None;
    }
    let non_root_total = usage.used_bytes.saturating_add(usage.available_bytes);
    let target_used =
        u64::try_from((u128::from(non_root_total) * u128::from(config.target_disk_percent)) / 100)
            .unwrap_or(u64::MAX);
    let needed = usage.used_bytes.saturating_sub(target_used);
    Some(needed.max(NIX_GC_MIN_FREED_BYTES))
}

async fn drain_stderr_bounded(mut reader: tokio::process::ChildStderr) -> String {
    let mut captured = Vec::new();
    let mut buf = [0_u8; 4_096];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if captured.len() < NIX_GC_STDERR_CAPTURE_BYTES_MAX {
                    let take = n.min(NIX_GC_STDERR_CAPTURE_BYTES_MAX - captured.len());
                    captured.extend_from_slice(&buf[..take]);
                }
            },
        }
    }
    assert!(captured.len() <= NIX_GC_STDERR_CAPTURE_BYTES_MAX);
    String::from_utf8_lossy(&captured).trim().to_owned()
}

pub struct NixGc {
    config: Option<NixGcConfig>,
    cooldown: std::time::Duration,
    last_run: tokio::sync::Mutex<Option<tokio::time::Instant>>,
}

impl NixGc {
    #[must_use]
    pub const fn new(config: Option<NixGcConfig>) -> Self {
        Self::with_cooldown(config, NIX_GC_COOLDOWN)
    }

    #[must_use]
    pub const fn with_cooldown(config: Option<NixGcConfig>, cooldown: std::time::Duration) -> Self {
        Self { config, cooldown, last_run: tokio::sync::Mutex::const_new(None) }
    }

    pub async fn maybe_collect(
        &self,
        probe_path: &std::path::Path,
        runtime_env: &crate::secrets::WorkerRuntimeEnv,
        nix_store_bin: &str,
        shutdown: &tokio_util::sync::CancellationToken,
    ) -> bool {
        let Some(config) = self.config else {
            return false;
        };
        if shutdown.is_cancelled() {
            return false;
        }
        let Ok(mut last_run) = self.last_run.try_lock() else {
            return false;
        };
        if let Some(previous) = *last_run
            && previous.elapsed() < self.cooldown
        {
            return false;
        }
        let store_path = std::path::Path::new(NIX_STORE);
        let usage = DiskUsage::for_path(store_path).or_else(|_| DiskUsage::for_path(probe_path));
        let before = match usage {
            Ok(before) => before,
            Err(error) => {
                tracing::warn!(%error, "failed to read disk usage before Nix store GC");
                return false;
            },
        };
        let Some(max_freed) = bytes_to_free(before, config) else {
            return false;
        };
        *last_run = Some(tokio::time::Instant::now());
        tracing::info!(
            used_percent = before.used_percent,
            trigger_disk_percent = config.trigger_disk_percent,
            target_disk_percent = config.target_disk_percent,
            max_freed_mib = max_freed / (1024 * 1024),
            "disk usage reached Nix GC trigger; collecting unreachable store paths"
        );
        let mut command = tokio::process::Command::new(nix_store_bin);
        command
            .args(["--gc", "--max-freed", &max_freed.to_string()])
            .env_clear()
            .env("PATH", &runtime_env.path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        if let Some(remote) = &runtime_env.nix_remote {
            command.env("NIX_REMOTE", remote);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                tracing::warn!(binary = nix_store_bin, %error, "failed to spawn nix-store --gc");
                return false;
            },
        };
        let stderr_reader =
            child.stderr.take().map(|stderr| tokio::spawn(drain_stderr_bounded(stderr)));
        let status = tokio::select! {
            biased;
            () = shutdown.cancelled() => {
                if let Err(error) = child.kill().await {
                    tracing::debug!(%error, "failed to kill nix-store --gc on shutdown");
                }
                if let Some(handle) = stderr_reader {
                    handle.abort();
                }
                return false;
            },
            waited = tokio::time::timeout(NIX_GC_TIMEOUT, child.wait()) => waited,
        };
        *last_run = Some(tokio::time::Instant::now());
        match status {
            Ok(Ok(exit)) if exit.success() => {
                if let Some(handle) = stderr_reader {
                    handle.abort();
                }
                let after =
                    DiskUsage::for_path(store_path).or_else(|_| DiskUsage::for_path(probe_path));
                let after_pct = after.map_or(before.used_percent, |u| u.used_percent);
                tracing::info!(
                    before_percent = before.used_percent,
                    after_percent = after_pct,
                    "Nix store garbage collection finished"
                );
                true
            },
            Ok(Ok(exit)) => {
                let stderr = match stderr_reader {
                    Some(handle) => handle.await.unwrap_or_default(),
                    None => String::new(),
                };
                tracing::warn!(%exit, %stderr, "nix-store --gc exited with non-zero status");
                false
            },
            Ok(Err(error)) => {
                if let Some(handle) = stderr_reader {
                    handle.abort();
                }
                tracing::warn!(%error, "failed to wait for nix-store --gc");
                false
            },
            Err(_) => {
                if let Err(error) = child.kill().await {
                    tracing::debug!(%error, "failed to kill timed-out nix-store --gc");
                }
                if let Some(handle) = stderr_reader {
                    handle.abort();
                }
                tracing::warn!("nix-store --gc timed out");
                false
            },
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn computes_bytes_to_free_above_trigger_and_skips_below() {
        let gib = 1024_u64 * 1024 * 1024;
        let config = crate::nix_gc::NixGcConfig::try_new(75, 70).unwrap();
        let below = crate::nix_gc::DiskUsage::from_counts(340 * gib, 121 * gib);
        assert_eq!(below.used_percent, 74);
        assert_eq!(crate::nix_gc::bytes_to_free(below, config), None);

        let at_trigger = crate::nix_gc::DiskUsage::from_counts(346 * gib, 115 * gib);
        assert_eq!(at_trigger.used_percent, 76);
        let to_free = crate::nix_gc::bytes_to_free(at_trigger, config).unwrap();
        assert!(to_free >= 20 * gib && to_free <= 30 * gib, "unexpected to_free={to_free}");
    }

    #[test]
    fn rejects_invalid_gc_percent_pairs() {
        assert!(crate::nix_gc::NixGcConfig::try_new(75, 75).is_none());
        assert!(crate::nix_gc::NixGcConfig::try_new(75, 80).is_none());
        assert!(crate::nix_gc::NixGcConfig::try_new(1, 0).is_none());
        assert!(crate::nix_gc::NixGcConfig::try_new(100, 70).is_none());
        assert!(crate::nix_gc::NixGcConfig::try_new(75, 70).is_some());
    }

    #[tokio::test]
    async fn invokes_nix_store_gc_without_delete_generations_flag() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!("garimpo-nix-gc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let args_log = dir.join("gc-args.txt");
        let fake_nix_store = dir.join("nix-store");
        std::fs::write(
            &fake_nix_store,
            format!(
                concat!(
                    "#!/bin/sh\n",
                    "printf '%s\\n' \"$*\" > '{}'\n",
                    "i=0\n",
                    "while [ \"$i\" -lt 2500 ]; do\n",
                    "  printf 'deleting /nix/store/00000000000000000000000000000000-item-%d\\n' ",
                    "\"$i\" >&2\n",
                    "  i=$((i + 1))\n",
                    "done\n",
                    "exit 0\n",
                ),
                args_log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake_nix_store, std::fs::Permissions::from_mode(0o755)).unwrap();

        let gc = crate::nix_gc::NixGc::with_cooldown(
            Some(crate::nix_gc::NixGcConfig::try_new(2, 1).unwrap()),
            std::time::Duration::from_secs(60),
        );
        let runtime = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let shutdown = tokio_util::sync::CancellationToken::new();
        let ran =
            gc.maybe_collect(&dir, &runtime, fake_nix_store.to_str().unwrap(), &shutdown).await;
        assert!(ran);
        let recorded = std::fs::read_to_string(&args_log).unwrap();
        assert!(recorded.starts_with("--gc --max-freed "), "unexpected args: {recorded}");
        assert!(!recorded.contains("-d"), "must never delete profiles/generations");
        assert!(
            !gc.maybe_collect(&dir, &runtime, fake_nix_store.to_str().unwrap(), &shutdown).await,
            "second call within cooldown must be skipped"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
