const INTERVAL: std::time::Duration = std::time::Duration::from_hours(1);

async fn remove(path: std::path::PathBuf) -> std::io::Result<()> {
    match tokio::fs::remove_file(path).await {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

async fn remove_orphans(
    pool: &database::Pool,
    store: &crate::cache::store::LocalNarStore,
    hashes: Vec<database::types::Sha256Digest>,
) -> Result<(), stop::Error> {
    let lock = store.lock(true).await?;
    let query = hashes.clone();
    let known = database::within(
        database::Budget::of(1),
        pool.read(async move |connection| {
            database::queries::nix_cache::known_nars(connection, &query).await
        }),
    )
    .await?;
    let known: std::collections::BTreeSet<_> = known.into_iter().collect();
    for hash in hashes {
        if !known.contains(&hash) {
            remove(store.nar_path(&hash)).await?;
        }
    }
    drop(lock);
    Ok(())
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
                    && let Ok(meta) = file.metadata().await
                    && time::OffsetDateTime::from(meta.modified()?) < pool.now().get() - INTERVAL
                {
                    remove(file.path()).await?;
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

pub async fn collect(
    pool: &database::Pool,
    store: &crate::cache::store::LocalNarStore,
    max_age: time::Duration,
    max_bytes: i64,
) -> Result<usize, stop::Error> {
    let mut removed = 0_usize;
    loop {
        let lock = store.lock(true).await?;
        let victims = database::within(
            database::Budget::of(1),
            pool.write(async move |connection| {
                database::queries::nix_cache::prune(connection, max_age, max_bytes).await
            }),
        )
        .await?;
        let count = victims.len();
        for hash in victims {
            remove(store.nar_path(&hash)).await?;
        }
        drop(lock);
        removed = removed.saturating_add(count);
        if count < usize::from(database::queries::nix_cache::PRUNE_BATCH) {
            break;
        }
    }
    reconcile(pool, store).await?;
    Ok(removed)
}

pub async fn run(
    pool: database::Pool,
    store: std::sync::Arc<crate::cache::store::LocalNarStore>,
    max_age: time::Duration,
    max_bytes: i64,
    stop: stop::Stop,
) -> Result<(), stop::Error> {
    let mut timer = tokio::time::interval(INTERVAL);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            () = stop.closed() => return Ok(()),
            _ = timer.tick() => {}
        }
        tokio::select! {
            () = stop.closed() => return Ok(()),
            result = collect(&pool, &store, max_age, max_bytes) => match result {
                Ok(removed) => tracing::info!(removed, "collected Nix cache"),
                Err(error) => tracing::error!(%error, "Nix cache cleanup failed"),
            },
        }
    }
}
