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

fn is_lowercase_hex_byte(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Shard(u8);

impl Shard {
    fn parse(name: &str) -> Option<Self> {
        if name.len() != 2 || !name.bytes().all(is_lowercase_hex_byte) {
            return None;
        }
        u8::from_str_radix(name, 16).ok().map(Self)
    }

    fn dir_name(self) -> String {
        format!("{:02x}", self.0)
    }
}

struct NarDirs {
    has_tmp: bool,
    shards: std::collections::BTreeSet<Shard>,
}

fn list_nar_dirs(nar_root: &std::path::Path) -> std::io::Result<NarDirs> {
    let mut has_tmp = false;
    let mut shards = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(nar_root)? {
        let dir = entry?;
        let name = dir.file_name();
        let Some(name) = name.to_str() else { continue };
        let shard = Shard::parse(name);
        if shard.is_none() && name != ".tmp" {
            continue;
        }
        let Some(file_type) = ignore_missing(dir.file_type())? else { continue };
        if !file_type.is_dir() {
            continue;
        }
        if let Some(shard) = shard {
            shards.insert(shard);
        } else {
            has_tmp = true;
        }
    }
    Ok(NarDirs { has_tmp, shards })
}

fn clean_stale_tmp(tmp_dir: &std::path::Path, cutoff: time::OffsetDateTime) -> std::io::Result<()> {
    let Some(entries) = ignore_missing(std::fs::read_dir(tmp_dir))? else {
        return Ok(());
    };
    for entry in entries {
        let file = entry?;
        let filename = file.file_name();
        let Some(filename) = filename.to_str() else { continue };
        if !filename.starts_with("nar.")
            || std::path::Path::new(filename).extension().is_none_or(|ext| ext != "tmp")
        {
            continue;
        }
        let Some(meta) = ignore_missing(file.metadata())? else { continue };
        if time::OffsetDateTime::from(meta.modified()?) < cutoff {
            ignore_missing(std::fs::remove_file(file.path()))?;
        }
    }
    Ok(())
}

fn parse_shard_nar_filename(shard: Shard, filename: &str) -> Option<database::types::Sha256Digest> {
    let hex = filename.strip_suffix(".nar.zst")?;
    if !hex.bytes().all(is_lowercase_hex_byte) {
        return None;
    }
    let hash = database::types::nix_cache::decode_hex_sha256(hex).ok()?;
    (hash.as_bytes()[0] == shard.0).then_some(hash)
}

fn scan_shard(
    nar_root: &std::path::Path,
    shard: Shard,
) -> std::io::Result<Vec<database::types::Sha256Digest>> {
    let Some(entries) = ignore_missing(std::fs::read_dir(nar_root.join(shard.dir_name())))? else {
        return Ok(Vec::new());
    };
    let mut hashes = Vec::new();
    for entry in entries {
        let file = entry?;
        let filename = file.file_name();
        let Some(filename) = filename.to_str() else { continue };
        if let Some(hash) = parse_shard_nar_filename(shard, filename) {
            hashes.push(hash);
        }
    }
    Ok(hashes)
}

async fn reconcile_nar_dir<F, Fut>(
    nar_root: &std::path::Path,
    cutoff: time::OffsetDateTime,
    mut on_batch: F,
) -> Result<(), stop::Error>
where
    F: FnMut(Vec<database::types::Sha256Digest>) -> Fut,
    Fut: std::future::Future<Output = Result<(), stop::Error>>,
{
    let batch_size = usize::from(database::queries::nix_cache::PRUNE_BATCH);
    let list_root = nar_root.to_owned();
    let dirs = tokio::task::spawn_blocking(move || list_nar_dirs(&list_root)).await??;
    if dirs.has_tmp {
        let tmp_dir = nar_root.join(".tmp");
        tokio::task::spawn_blocking(move || clean_stale_tmp(&tmp_dir, cutoff)).await??;
    }
    let mut pending = Vec::with_capacity(batch_size);
    for shard in dirs.shards {
        let scan_root = nar_root.to_owned();
        let shard_hashes =
            tokio::task::spawn_blocking(move || scan_shard(&scan_root, shard)).await??;
        for hash in shard_hashes {
            pending.push(hash);
            if pending.len() == batch_size {
                on_batch(std::mem::take(&mut pending)).await?;
            }
        }
    }
    if !pending.is_empty() {
        on_batch(pending).await?;
    }
    Ok(())
}

async fn reconcile(
    pool: &database::Pool,
    store: &crate::cache::store::LocalNarStore,
) -> Result<(), stop::Error> {
    let nar_root = store.root().join("nar");
    let cutoff = pool.now().get() - INTERVAL;
    reconcile_nar_dir(&nar_root, cutoff, |batch| remove_orphans(pool, store, batch)).await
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

#[cfg(test)]
mod tests {
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let path = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    fn digest_for_index(index: u32) -> database::types::Sha256Digest {
        let mut bytes = [0_u8; 32];
        bytes[..4].copy_from_slice(&index.to_le_bytes());
        database::types::Sha256Digest::from(bytes)
    }

    fn write_file_with_mtime(path: &std::path::Path, modified: std::time::SystemTime) {
        let file = std::fs::File::create(path).unwrap();
        file.set_modified(modified).unwrap();
    }

    #[test]
    fn shard_parses_only_the_names_it_writes() {
        for byte in 0..=u8::MAX {
            let shard = super::Shard(byte);
            assert_eq!(super::Shard::parse(&shard.dir_name()), Some(shard));
        }
        for name in ["", "a", "abc", "AB", "aB", "zz", "+1", ".tmp", "\u{e9}"] {
            assert_eq!(super::Shard::parse(name), None, "{name}");
        }
    }

    #[test]
    fn parse_shard_nar_filename_matches_canonical_lowercase_only() {
        let dir = TempDir::new("retention-parse");
        let store = crate::cache::store::LocalNarStore::new(dir.0.clone());
        let hash = digest_for_index(0x00ef_cdab);
        let hex = database::types::nix_cache::encode_hex_sha256(&hash);
        let shard = super::Shard(0xab);
        let filename = format!("{hex}.nar.zst");

        assert_eq!(super::parse_shard_nar_filename(shard, &filename), Some(hash));
        assert_eq!(dir.0.join("nar").join(shard.dir_name()).join(&filename), store.nar_path(&hash));

        let uppercase_all = format!("{}.nar.zst", hex.to_ascii_uppercase());
        assert_ne!(uppercase_all, filename);
        assert_eq!(super::parse_shard_nar_filename(shard, &uppercase_all), None);

        let uppercase_tail = format!("ab{}.nar.zst", hex[2..].to_ascii_uppercase());
        assert_ne!(uppercase_tail, filename);
        assert_eq!(super::parse_shard_nar_filename(shard, &uppercase_tail), None);

        assert_eq!(super::parse_shard_nar_filename(super::Shard(0xac), &filename), None);

        assert_eq!(super::parse_shard_nar_filename(shard, &format!("{hex}.nar")), None);
        assert_eq!(super::parse_shard_nar_filename(shard, &format!("{hex}.nar.zst.tmp")), None);
        assert_eq!(super::parse_shard_nar_filename(shard, "ab1234.nar.zst"), None);
    }

    #[test]
    fn list_nar_dirs_keeps_tmp_and_lowercase_hex_directories_only() {
        let dir = TempDir::new("retention-list-dirs");
        let nar_root = dir.0.join("nar");
        std::fs::create_dir_all(nar_root.join(".tmp")).unwrap();
        std::fs::create_dir_all(nar_root.join("0a")).unwrap();
        std::fs::create_dir_all(nar_root.join("ff")).unwrap();
        std::fs::create_dir_all(nar_root.join("AB")).unwrap();
        std::fs::create_dir_all(nar_root.join("zz")).unwrap();
        std::fs::create_dir_all(nar_root.join("a")).unwrap();
        std::fs::create_dir_all(nar_root.join("abc")).unwrap();
        std::fs::write(nar_root.join("1b"), b"not-a-dir").unwrap();
        std::os::unix::fs::symlink(nar_root.join("0a"), nar_root.join("2c")).unwrap();

        let listed = super::list_nar_dirs(&nar_root).unwrap();
        assert!(listed.has_tmp);
        assert_eq!(
            listed.shards,
            std::collections::BTreeSet::from([super::Shard(0x0a), super::Shard(0xff)])
        );
    }

    #[test]
    fn clean_stale_tmp_prunes_only_expired_nar_tmp_files() {
        let dir = TempDir::new("retention-tmp");
        let tmp_dir = dir.0.join(".tmp");
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let base =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let stale_time = base - std::time::Duration::from_secs(1);
        let exact_time = base;
        let fresh_time = base + std::time::Duration::from_secs(60);
        let cutoff = time::OffsetDateTime::from(base);

        let stale = tmp_dir.join("nar.old.tmp");
        let exact = tmp_dir.join("nar.exact.tmp");
        let fresh = tmp_dir.join("nar.fresh.tmp");
        let other_prefix = tmp_dir.join("other.old.tmp");
        let other_suffix = tmp_dir.join("nar.old.bak");

        write_file_with_mtime(&stale, stale_time);
        write_file_with_mtime(&exact, exact_time);
        write_file_with_mtime(&fresh, fresh_time);
        write_file_with_mtime(&other_prefix, stale_time);
        write_file_with_mtime(&other_suffix, stale_time);

        super::clean_stale_tmp(&tmp_dir, cutoff).unwrap();

        assert!(!stale.exists());
        assert!(exact.exists());
        assert!(fresh.exists());
        assert!(other_prefix.exists());
        assert!(other_suffix.exists());

        super::clean_stale_tmp(&dir.0.join("missing"), cutoff).unwrap();
    }

    #[test]
    fn scan_shard_ignores_missing_dir_and_non_canonical_entries() {
        let dir = TempDir::new("retention-scan-shard");
        let shard = super::Shard(0xab);
        assert_eq!(super::scan_shard(&dir.0, shard).unwrap(), Vec::new());

        let shard_dir = dir.0.join("ab");
        std::fs::create_dir_all(&shard_dir).unwrap();

        let valid = digest_for_index(0x00ef_cdab);
        let valid_hex = database::types::nix_cache::encode_hex_sha256(&valid);
        assert!(valid_hex.starts_with("ab"));
        std::fs::write(shard_dir.join(format!("{valid_hex}.nar.zst")), b"").unwrap();

        let uppercase_hex = format!("ab{}", valid_hex[2..].to_ascii_uppercase());
        assert_ne!(uppercase_hex, valid_hex);
        std::fs::write(shard_dir.join(format!("{uppercase_hex}.nar.zst")), b"").unwrap();

        let mismatched = digest_for_index(0x0000_00cd);
        let mismatched_hex = database::types::nix_cache::encode_hex_sha256(&mismatched);
        std::fs::write(shard_dir.join(format!("{mismatched_hex}.nar.zst")), b"").unwrap();

        std::fs::write(shard_dir.join("notes.txt"), b"").unwrap();

        let scanned = super::scan_shard(&dir.0, shard).unwrap();
        assert_eq!(scanned, vec![valid]);
    }

    #[tokio::test]
    async fn reconcile_nar_dir_chunks_batches_above_prune_batch_and_cleans_tmp() {
        let dir = TempDir::new("retention-reconcile-batches");
        let store = crate::cache::store::LocalNarStore::new(dir.0.clone());
        store.ensure_ready().unwrap();
        let nar_root = dir.0.join("nar");

        let tmp_dir = nar_root.join(".tmp");
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let base =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let stale_tmp = tmp_dir.join("nar.stale.tmp");
        let fresh_tmp = tmp_dir.join("nar.fresh.tmp");
        write_file_with_mtime(&stale_tmp, base - std::time::Duration::from_secs(120));
        write_file_with_mtime(&fresh_tmp, base + std::time::Duration::from_secs(120));

        let batch_size = usize::from(database::queries::nix_cache::PRUNE_BATCH);
        let total = batch_size * 2 + 37;
        let mut expected = std::collections::BTreeSet::new();
        for index in 0..u32::try_from(total).unwrap() {
            let hash = digest_for_index(index);
            let path = store.nar_path(&hash);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"").unwrap();
            assert!(expected.insert(hash));
        }

        let upper_dir = nar_root.join("AB");
        std::fs::create_dir_all(&upper_dir).unwrap();
        let skipped_hash = digest_for_index(u32::try_from(total + 1).unwrap());
        let skipped_hex = database::types::nix_cache::encode_hex_sha256(&skipped_hash);
        std::fs::write(upper_dir.join(format!("{skipped_hex}.nar.zst")), b"").unwrap();

        let mut batch_sizes = Vec::new();
        let mut observed = std::collections::BTreeSet::new();
        super::reconcile_nar_dir(&nar_root, time::OffsetDateTime::from(base), |batch| {
            batch_sizes.push(batch.len());
            for hash in batch {
                assert!(observed.insert(hash));
            }
            async { Ok(()) }
        })
        .await
        .unwrap();

        assert_eq!(batch_sizes, vec![batch_size, batch_size, 37]);
        assert_eq!(observed, expected);
        assert!(!stale_tmp.exists());
        assert!(fresh_tmp.exists());
    }
}
