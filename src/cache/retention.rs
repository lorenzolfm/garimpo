use std::os::unix::fs::MetadataExt as _;

const PRUNE_BATCHES_MAX: usize = 64;
const UNLINK_CHUNK: u16 = 64;
const UPSTREAM_PAGES_MAX: usize = 4096;
const RECONCILE_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(30);
const MACHINE_MAX_AGE_DEFAULT: time::Duration = time::Duration::days(3);
const INTERVAL: std::time::Duration = std::time::Duration::from_hours(1);

const _: () = assert!(PRUNE_BATCHES_MAX > 0);
const _: () = assert!(UNLINK_CHUNK > 0);
const _: () = assert!(UNLINK_CHUNK <= database::queries::nix_cache::PRUNE_BATCH);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    max_age: time::Duration,
    max_bytes: i64,
    target_bytes: i64,
    machines: MachinePolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MachinePolicy {
    max_age: time::Duration,
    max_bytes: i64,
}

impl MachinePolicy {
    #[must_use]
    pub fn new(max_age: time::Duration, max_bytes: i64) -> Option<Self> {
        (max_age.is_positive() && max_bytes > 0).then_some(Self { max_age, max_bytes })
    }

    #[must_use]
    pub const fn max_age(self) -> time::Duration {
        self.max_age
    }

    #[must_use]
    pub const fn max_bytes(self) -> i64 {
        self.max_bytes
    }

    const fn target_bytes(self) -> i64 {
        self.max_bytes - self.max_bytes / 5
    }
}

impl Policy {
    #[must_use]
    pub fn new(max_age: time::Duration, max_bytes: i64, target_bytes: i64) -> Option<Self> {
        if !max_age.is_positive() || !(0..max_bytes).contains(&target_bytes) {
            return None;
        }
        let machines = MachinePolicy {
            max_age: max_age.min(MACHINE_MAX_AGE_DEFAULT),
            max_bytes: features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT,
        };
        Some(Self { max_age, max_bytes, target_bytes, machines })
    }

    #[must_use]
    pub fn with_machines(self, machines: MachinePolicy) -> Option<Self> {
        (machines.max_age <= self.max_age).then_some(Self { machines, ..self })
    }

    #[must_use]
    pub const fn machines(self) -> MachinePolicy {
        self.machines
    }
}

fn ignore_missing<T>(result: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

struct LockedNar {
    hash: database::types::Sha256Digest,
    path: std::path::PathBuf,
    file: std::fs::File,
}

fn lock_unlink_chunk(
    store: &crate::cache::store::LocalNarStore,
    hashes: &[database::types::Sha256Digest],
) -> Result<Vec<LockedNar>, stop::Error> {
    assert_ne!(hashes.len(), 0);
    assert!(hashes.len() <= usize::from(UNLINK_CHUNK));
    let mut locked = Vec::with_capacity(hashes.len());
    for hash in hashes {
        let path = store.nar_path(hash);
        let Some(metadata) = ignore_missing(std::fs::symlink_metadata(&path))? else {
            continue;
        };
        if !metadata.is_file() {
            ignore_missing(std::fs::remove_file(&path))?;
            continue;
        }
        let Some(file) = ignore_missing(std::fs::File::open(&path))? else {
            continue;
        };
        match file.try_lock() {
            Ok(()) => {},
            Err(std::fs::TryLockError::WouldBlock) => continue,
            Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
        }
        let file_meta = file.metadata()?;
        let Some(current_meta) = ignore_missing(std::fs::symlink_metadata(&path))? else {
            continue;
        };
        if !current_meta.is_file()
            || current_meta.dev() != file_meta.dev()
            || current_meta.ino() != file_meta.ino()
        {
            continue;
        }
        locked.push(LockedNar { hash: *hash, path, file });
    }
    assert!(locked.len() <= hashes.len());
    Ok(locked)
}

fn unlink_locked_chunk(
    locked: Vec<LockedNar>,
    known: &std::collections::BTreeSet<database::types::Sha256Digest>,
) -> Result<(), stop::Error> {
    assert_ne!(locked.len(), 0);
    assert!(locked.len() <= usize::from(UNLINK_CHUNK));
    assert!(known.len() <= locked.len());
    for entry in locked {
        if !known.contains(&entry.hash) {
            ignore_missing(std::fs::remove_file(&entry.path))?;
        }
        drop(entry.file);
    }
    Ok(())
}

async fn remove_unreferenced(
    pool: &database::Pool,
    store: &crate::cache::store::LocalNarStore,
    hashes: Vec<database::types::Sha256Digest>,
) -> Result<(), stop::Error> {
    assert!(hashes.len() <= usize::from(database::queries::nix_cache::PRUNE_BATCH));
    if hashes.is_empty() {
        return Ok(());
    }
    store.wait_for_readers().await?;
    for chunk in hashes.chunks(usize::from(UNLINK_CHUNK)) {
        let chunk = chunk.to_vec();
        let store_clone = store.clone();
        let locked =
            tokio::task::spawn_blocking(move || lock_unlink_chunk(&store_clone, &chunk)).await??;
        if locked.is_empty() {
            continue;
        }
        let candidates: Vec<_> = locked.iter().map(|entry| entry.hash).collect();
        let candidate_count = candidates.len();
        let known = database::within(
            database::Budget::of(1),
            pool.read(async move |connection| {
                database::queries::nix_cache::known_nars(connection, &candidates).await
            }),
        )
        .await?;
        let known: std::collections::BTreeSet<_> = known.into_iter().collect();
        assert!(known.len() <= candidate_count);
        tokio::task::spawn_blocking(move || unlink_locked_chunk(locked, &known)).await??;
    }
    Ok(())
}

#[cfg(feature = "testing")]
pub async fn remove_unreferenced_for_test(
    pool: &database::Pool,
    store: &crate::cache::store::LocalNarStore,
    hashes: Vec<database::types::Sha256Digest>,
) -> Result<(), stop::Error> {
    remove_unreferenced(pool, store, hashes).await
}

async fn remove_orphans(
    pool: &database::Pool,
    store: &crate::cache::store::LocalNarStore,
    mut hashes: Vec<database::types::Sha256Digest>,
) -> Result<(), stop::Error> {
    assert!(hashes.len() <= usize::from(database::queries::nix_cache::PRUNE_BATCH));
    if hashes.is_empty() {
        return Ok(());
    }
    let query = hashes.clone();
    let candidate_count = query.len();
    let known = database::within(
        database::Budget::of(1),
        pool.read(async move |connection| {
            database::queries::nix_cache::known_nars(connection, &query).await
        }),
    )
    .await?;
    let known: std::collections::BTreeSet<_> = known.into_iter().collect();
    assert!(known.len() <= candidate_count);
    hashes.retain(|hash| !known.contains(hash));
    remove_unreferenced(pool, store, hashes).await
}

async fn reconcile(
    pool: &database::Pool,
    store: &crate::cache::store::LocalNarStore,
) -> Result<(), stop::Error> {
    let mut hashes = Vec::with_capacity(usize::from(database::queries::nix_cache::PRUNE_BATCH));
    let mut dirs = tokio::fs::read_dir(store.root().join("nar")).await?;
    while let Some(dir) = dirs.next_entry().await? {
        let name = dir.file_name();
        let Some(name) = name.to_str() else { continue };
        let temporary = name == ".tmp";
        if !(temporary || name.len() == 2 && name.bytes().all(|byte| byte.is_ascii_hexdigit()))
            || !dir.file_type().await?.is_dir()
        {
            continue;
        }
        let mut entries = tokio::fs::read_dir(dir.path()).await?;
        while let Some(file) = entries.next_entry().await? {
            let filename = file.file_name();
            let Some(filename) = filename.to_str() else { continue };
            if temporary {
                if filename.starts_with("nar.")
                    && file.path().extension().is_some_and(|ext| ext == "tmp")
                    && let Some(meta) = ignore_missing(file.metadata().await)?
                    && time::OffsetDateTime::from(meta.modified()?) < pool.now().get() - INTERVAL
                {
                    ignore_missing(tokio::fs::remove_file(file.path()).await)?;
                }
            } else if let Some(hex) = filename.strip_suffix(".nar.zst")
                && let Ok(hash) = database::types::nix_cache::decode_hex_sha256(hex)
                && file.path() == store.nar_path(&hash)
            {
                hashes.push(hash);
                if hashes.len() == usize::from(database::queries::nix_cache::PRUNE_BATCH) {
                    remove_orphans(pool, store, std::mem::take(&mut hashes)).await?;
                }
            }
        }
    }
    if !hashes.is_empty() {
        remove_orphans(pool, store, hashes).await?;
    }
    Ok(())
}

async fn mark_upstream(pool: &database::Pool) -> Result<usize, stop::Error> {
    let mut after = None;
    let mut marked = 0_usize;
    for _ in 0..UPSTREAM_PAGES_MAX {
        let page = database::within(
            database::Budget::of(2),
            features::nix_cache::mark_upstream_page(pool, after),
        )
        .await?;
        marked += page.marked;
        if page.next.is_none() {
            return Ok(marked);
        }
        assert!(page.next > after, "pages of narinfos advance");
        after = page.next;
    }
    tracing::warn!(marked, "Nix cache upstream check reached its page limit");
    Ok(marked)
}

async fn prune_machine_paths(
    pool: &database::Pool,
    policy: MachinePolicy,
) -> Result<i64, database::Error> {
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            database::queries::nix_cache::prune_machine_paths(
                connection,
                policy.max_age,
                policy.target_bytes(),
            )
            .await
        }),
    )
    .await
}

pub async fn collect(
    pool: &database::Pool,
    store: &crate::cache::store::LocalNarStore,
    policy: Policy,
) -> Result<usize, stop::Error> {
    let Some(collector_lock) = store.try_lock_retention().await? else {
        tracing::info!("skipping Nix cache cleanup because another collection is active");
        return Ok(0);
    };
    let Policy { max_age, max_bytes, target_bytes, machines } = policy;
    let upstream = mark_upstream(pool).await?;
    let machine_paths = prune_machine_paths(pool, machines).await?;
    let mut budget = None;
    let mut removed = 0_usize;
    for _ in 0..PRUNE_BATCHES_MAX {
        let (limit, victims) = database::within(
            database::Budget::of(1),
            pool.write(async move |connection| {
                let limit = if let Some(limit) = budget {
                    limit
                } else {
                    let bytes = database::queries::nix_cache::cache_bytes(connection).await?;
                    if bytes > max_bytes { target_bytes } else { max_bytes }
                };
                let victims =
                    database::queries::nix_cache::prune(connection, max_age, limit).await?;
                Ok((limit, victims))
            }),
        )
        .await?;
        if let Some(previous) = budget {
            assert_eq!(limit, previous);
        }
        budget = Some(limit);
        let count = victims.len();
        remove_unreferenced(pool, store, victims).await?;
        removed += count;
        if count < usize::from(database::queries::nix_cache::PRUNE_BATCH) {
            break;
        }
    }
    if removed == PRUNE_BATCHES_MAX * usize::from(database::queries::nix_cache::PRUNE_BATCH) {
        tracing::warn!(removed, "Nix cache cleanup reached its batch limit");
    }
    tokio::time::timeout(RECONCILE_TIMEOUT, reconcile(pool, store)).await??;
    let bytes = database::within(
        database::Budget::of(1),
        pool.read(async |connection| database::queries::nix_cache::cache_bytes(connection).await),
    )
    .await?;
    if bytes > max_bytes {
        tracing::warn!(bytes, max_bytes, "Nix cache still above high watermark after cleanup");
    }
    tracing::info!(
        removed,
        upstream,
        machine_paths,
        bytes,
        max_bytes,
        target_bytes,
        "collected Nix cache"
    );
    drop(collector_lock);
    Ok(removed)
}

pub async fn run(
    pool: database::Pool,
    store: std::sync::Arc<crate::cache::store::LocalNarStore>,
    policy: Policy,
    stop: stop::Stop,
) -> Result<(), stop::Error> {
    const { assert!(RECONCILE_TIMEOUT.as_secs() < INTERVAL.as_secs()) };
    let mut timer = tokio::time::interval(INTERVAL);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            () = stop.closed() => return Ok(()),
            _ = timer.tick() => {}
        }
        tokio::select! {
            () = stop.closed() => return Ok(()),
            result = collect(&pool, &store, policy) => match result {
                Ok(_) => {},
                Err(error) => tracing::error!(%error, "Nix cache cleanup failed"),
            },
        }
    }
}
