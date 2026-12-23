pub const MACHINE_PRIORITY_OFFSET: i32 = 10;
pub const MACHINE_BYTES_MAX_DEFAULT: i64 = 10 * 1024 * 1024 * 1024;

const _: () = assert!(MACHINE_PRIORITY_OFFSET > 0);
const _: () = assert!(MACHINE_BYTES_MAX_DEFAULT > 0);

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterOutcome {
    Registered,
    AlreadyRegistered,
    NameTaken,
    KeyNameTaken,
    KeyAlreadyUsed,
    Full,
}

pub async fn register(
    pool: &database::Pool,
    name: database::types::WorkerName,
    public_key: database::types::nix_cache::NixMachineKey,
) -> Result<RegisterOutcome, database::Error> {
    pool.write(async move |connection| {
        let machines = database::queries::nix_cache_machines::list(connection).await?;
        if let Some(known) =
            machines.iter().find(|machine| machine.public_key.is_same_key(&public_key))
        {
            let same = known.is_active() && known.name == name && known.public_key == public_key;
            return Ok(if same {
                RegisterOutcome::AlreadyRegistered
            } else {
                RegisterOutcome::KeyAlreadyUsed
            });
        }
        let mut active = machines.iter().filter(|machine| machine.is_active());
        if active.clone().any(|machine| machine.name == name) {
            return Ok(RegisterOutcome::NameTaken);
        }
        if active.any(|machine| machine.public_key.name() == public_key.name()) {
            return Ok(RegisterOutcome::KeyNameTaken);
        }
        if machines.len() >= usize::from(database::queries::nix_cache_machines::MACHINES_MAX) {
            return Ok(RegisterOutcome::Full);
        }
        let machine =
            database::queries::nix_cache_machines::insert(connection, &name, &public_key).await?;
        assert!(machine.is_active());
        Ok(RegisterOutcome::Registered)
    })
    .await
}

pub async fn list(
    pool: &database::Pool,
) -> Result<Vec<database::queries::nix_cache_machines::Machine>, database::Error> {
    pool.read(async |connection| database::queries::nix_cache_machines::list(connection).await)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    pub machines: Vec<database::queries::nix_cache_machines::Machine>,
    pub used_bytes: i64,
}

pub async fn list_with_usage(pool: &database::Pool) -> Result<Inventory, database::Error> {
    pool.read(async |connection| {
        let machines = database::queries::nix_cache_machines::list(connection).await?;
        let used_bytes = database::queries::nix_cache::machine_bytes(connection).await?;
        Ok(Inventory { machines, used_bytes })
    })
    .await
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevokeOutcome {
    Revoked,
    NotActive,
}

pub async fn revoke(
    pool: &database::Pool,
    name: database::types::WorkerName,
) -> Result<RevokeOutcome, database::Error> {
    pool.write(async move |connection| {
        let revoked = database::queries::nix_cache_machines::revoke(connection, &name).await?;
        Ok(if revoked { RevokeOutcome::Revoked } else { RevokeOutcome::NotActive })
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    UnknownCache,
    UnknownMachine,
    Revoked,
    KeyNameConflict,
    Signature(&'static str),
    OverBudget { used: i64, max: i64 },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownCache => formatter.write_str("the cache does not exist"),
            Self::UnknownMachine => {
                formatter.write_str("the machine is not registered to publish builds")
            },
            Self::Revoked => formatter.write_str("the machine's registration was revoked"),
            Self::KeyNameConflict => formatter.write_str(
                "the machine's key has the name of the cache's own key or of an upstream key",
            ),
            Self::Signature(reason) => {
                write!(formatter, "the machine's key did not sign this path: {reason}")
            },
            Self::OverBudget { used, max } => write!(
                formatter,
                "machines already store {used} of {max} bytes; cleanup makes room every hour"
            ),
        }
    }
}

impl std::error::Error for Refusal {}

#[must_use]
pub fn has_usable_key(
    cache: &database::queries::nix_cache::NixCacheRow,
    machine: &database::queries::nix_cache_machines::Machine,
) -> bool {
    let name = machine.public_key.name();
    cache.name.as_str() != name
        && cache.upstream_keys().as_slice().iter().all(|key| key.name() != name)
}

async fn admit(
    connection: &mut database::ReadConnection<'_>,
    cache: &database::types::nix_cache::NixCacheName,
    machine: &database::types::WorkerName,
) -> Result<
    Result<
        (database::queries::nix_cache::NixCacheRow, database::queries::nix_cache_machines::Machine),
        Refusal,
    >,
    database::Error,
> {
    let Some(cache) = database::queries::nix_cache::find_cache_by_name(connection, cache).await?
    else {
        return Ok(Err(Refusal::UnknownCache));
    };
    let machines = database::queries::nix_cache_machines::list(connection).await?;
    let mut named = machines.into_iter().filter(|known| known.name == *machine).peekable();
    if named.peek().is_none() {
        return Ok(Err(Refusal::UnknownMachine));
    }
    let Some(machine) = named.find(database::queries::nix_cache_machines::Machine::is_active)
    else {
        return Ok(Err(Refusal::Revoked));
    };
    if !has_usable_key(&cache, &machine) {
        return Ok(Err(Refusal::KeyNameConflict));
    }
    Ok(Ok((cache, machine)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publisher {
    pub public_key: database::types::nix_cache::NixMachineKey,
    pub upstream_keys: database::types::nix_cache::NixUpstreamKeys,
}

pub async fn find_publisher(
    pool: &database::Pool,
    cache: &database::types::nix_cache::NixCacheName,
    machine: &database::types::WorkerName,
) -> Result<Result<Publisher, Refusal>, database::Error> {
    let (cache, machine) = (cache.clone(), machine.clone());
    let admitted =
        pool.read(async move |connection| admit(connection, &cache, &machine).await).await?;
    Ok(admitted.map(|(cache, machine)| Publisher {
        public_key: machine.public_key,
        upstream_keys: cache.upstream_keys().into_owned(),
    }))
}

pub async fn query_missing_paths(
    pool: &database::Pool,
    cache: &database::types::nix_cache::NixCacheName,
    machine: &database::types::WorkerName,
    store_paths: Vec<database::types::nix_cache::NixStorePath>,
) -> Result<Result<Vec<database::types::nix_cache::NixStorePath>, Refusal>, database::Error> {
    assert!(store_paths.len() <= crate::nix_cache::QUERY_MISSING_PATHS_PER_REQUEST_MAX);
    let (cache, machine) = (cache.clone(), machine.clone());
    let hashes: std::collections::BTreeSet<_> =
        store_paths.iter().map(database::types::nix_cache::NixStorePath::store_hash).collect();
    let hashes: Vec<_> = hashes.into_iter().collect();
    let present = pool
        .read(async move |connection| {
            let cache = match admit(connection, &cache, &machine).await? {
                Ok((cache, _)) => cache,
                Err(refusal) => return Ok(Err(refusal)),
            };
            present_hashes(connection, cache.id, &hashes).await.map(Ok)
        })
        .await?;
    Ok(present.map(|present| {
        store_paths.into_iter().filter(|path| !present.contains(&path.store_hash())).collect()
    }))
}

async fn present_hashes(
    connection: &mut database::ReadConnection<'_>,
    cache_id: database::types::NixCacheId,
    hashes: &[database::types::nix_cache::NixStoreHash],
) -> Result<std::collections::BTreeSet<database::types::nix_cache::NixStoreHash>, database::Error> {
    let mut present =
        database::queries::nix_cache::find_present_store_hashes(connection, cache_id, hashes)
            .await?;
    present.extend(
        database::queries::nix_cache_machines::find_present_store_hashes(
            connection, cache_id, hashes,
        )
        .await?,
    );
    Ok(present.into_iter().collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub cache: database::types::nix_cache::NixCacheName,
    pub machine: database::types::WorkerName,
    pub store_path: database::types::nix_cache::NixStorePath,
    pub nar: database::queries::nix_cache::NarInput,
    pub references: database::types::nix_cache::NixReferences,
    pub signature: database::types::nix_cache::NixSignature,
}

impl Upload {
    fn verify(
        &self,
        machine: &database::queries::nix_cache_machines::Machine,
    ) -> Result<(), Refusal> {
        let fingerprint = crate::nix_cache::narinfo_fingerprint(
            &self.store_path,
            &self.nar.nar_sha256,
            self.nar.nar_size,
            &self.references,
        );
        crate::nix_cache::verify_nix_signature(
            machine.public_key.as_str(),
            &fingerprint,
            self.signature.as_str(),
        )
        .map_err(Refusal::Signature)
    }
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorizeOutcome {
    Authorized,
    AlreadyPresent,
    Refused(Refusal),
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordOutcome {
    Recorded(crate::nix_cache::RecordNarinfoOutcome),
    Refused(Refusal),
}

async fn check_upload(
    connection: &mut database::ReadConnection<'_>,
    upload: &Upload,
    max_bytes: i64,
) -> Result<
    Result<
        Option<(
            database::queries::nix_cache::NixCacheRow,
            database::queries::nix_cache_machines::Machine,
        )>,
        Refusal,
    >,
    database::Error,
> {
    let (cache, machine) = match admit(connection, &upload.cache, &upload.machine).await? {
        Ok(admitted) => admitted,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if let Err(refusal) = upload.verify(&machine) {
        return Ok(Err(refusal));
    }
    let hash = upload.store_path.store_hash();
    if !present_hashes(connection, cache.id, &[hash]).await?.is_empty() {
        return Ok(Ok(None));
    }
    let used = database::queries::nix_cache::machine_bytes(connection).await?;
    if used.saturating_add(*upload.nar.file_size) > max_bytes {
        return Ok(Err(Refusal::OverBudget { used, max: max_bytes }));
    }
    Ok(Ok(Some((cache, machine))))
}

pub async fn authorize_upload(
    pool: &database::Pool,
    upload: &Upload,
    max_bytes: i64,
) -> Result<AuthorizeOutcome, database::Error> {
    let upload = upload.clone();
    let checked = pool
        .read(async move |connection| check_upload(connection, &upload, max_bytes).await)
        .await?;
    Ok(match checked {
        Ok(Some(_)) => AuthorizeOutcome::Authorized,
        Ok(None) => AuthorizeOutcome::AlreadyPresent,
        Err(refusal) => AuthorizeOutcome::Refused(refusal),
    })
}

pub async fn record_upload(
    pool: &database::Pool,
    upload: Upload,
    max_bytes: i64,
) -> Result<RecordOutcome, database::Error> {
    pool.write(async move |connection| {
        let (cache, machine) = match check_upload(connection, &upload, max_bytes).await? {
            Ok(Some(admitted)) => admitted,
            Ok(None) => {
                return Ok(RecordOutcome::Recorded(
                    crate::nix_cache::RecordNarinfoOutcome::AlreadyPresent,
                ));
            },
            Err(refusal) => return Ok(RecordOutcome::Refused(refusal)),
        };
        let outcome = database::queries::nix_cache_machines::record_path(
            connection,
            &database::queries::nix_cache_machines::PathInput {
                machine_id: machine.id,
                cache_id: cache.id,
                nar: upload.nar,
                store_path: upload.store_path.clone(),
                references_basenames: upload.references.clone(),
                signature: upload.signature.clone(),
            },
        )
        .await?;
        Ok(RecordOutcome::Recorded(outcome.into()))
    })
    .await
}

#[must_use]
pub fn builder_of<'machines>(
    machines: &'machines [database::queries::nix_cache_machines::Machine],
    store_path: &database::types::nix_cache::NixStorePath,
    nar_sha256: &database::types::Sha256Digest,
    nar_size: database::types::PositiveBigint,
    references: &database::types::nix_cache::NixReferences,
    signatures: &database::types::nix_cache::NixSignatures,
) -> Option<&'machines database::queries::nix_cache_machines::Machine> {
    if machines.is_empty() || signatures.as_slice().is_empty() {
        return None;
    }
    let fingerprint =
        crate::nix_cache::narinfo_fingerprint(store_path, nar_sha256, nar_size, references);
    machines.iter().find(|machine| {
        signatures.as_slice().iter().any(|signature| {
            crate::nix_cache::verify_nix_signature(
                machine.public_key.as_str(),
                &fingerprint,
                signature.as_str(),
            )
            .is_ok()
        })
    })
}

pub async fn get_cache_info(
    pool: &database::Pool,
    cache: &database::types::nix_cache::NixCacheName,
    machine: &database::types::WorkerName,
) -> Result<crate::nix_cache::CacheInfoOutcome, crate::nix_cache::Error> {
    let (cache, machine) = (cache.clone(), machine.clone());
    let admitted =
        pool.read(async move |connection| admit(connection, &cache, &machine).await).await?;
    let Ok((cache, _)) = admitted else {
        return Ok(crate::nix_cache::CacheInfoOutcome::NotFound);
    };
    let priority = cache.priority.saturating_add(MACHINE_PRIORITY_OFFSET);
    let priority = database::types::PositiveInteger::try_from(priority)
        .unwrap_or_else(|_| unreachable!("a positive priority plus an offset is positive"));
    Ok(crate::nix_cache::CacheInfoOutcome::Found(crate::nix_cache::render_cache_info(priority)?))
}

pub async fn get_narinfo(
    pool: &database::Pool,
    cache: &database::types::nix_cache::NixCacheName,
    machine: &database::types::WorkerName,
    store_hash: &database::types::nix_cache::NixStoreHash,
) -> Result<crate::nix_cache::NarinfoOutcome, crate::nix_cache::Error> {
    let (cache, machine, hash) = (cache.clone(), machine.clone(), store_hash.clone());
    let found = pool
        .read(async move |connection| {
            database::queries::nix_cache_machines::find_path(connection, &cache, &machine, &hash)
                .await
        })
        .await?;
    let Some(path) = found else {
        return Ok(crate::nix_cache::NarinfoOutcome::NotFound);
    };
    let body = crate::nix_cache::render_narinfo(&crate::nix_cache::Narinfo {
        store_path: &path.store_path,
        nar: &path.nar,
        references: &path.references_basenames,
        deriver: None,
        signatures: &[path.signature.as_str()],
        ca: None,
    })?;
    Ok(crate::nix_cache::NarinfoOutcome::Found(body))
}

pub async fn open_nar(
    pool: &database::Pool,
    reader: &dyn crate::nix_cache::NarReader,
    cache: &database::types::nix_cache::NixCacheName,
    machine: &database::types::WorkerName,
    nar_sha256: &database::types::Sha256Digest,
    mode: crate::nix_cache::NarReadMode,
) -> Result<crate::nix_cache::NarDownloadOutcome, crate::nix_cache::Error> {
    let (cache, machine, hash) = (cache.clone(), machine.clone(), *nar_sha256);
    let guard = reader.read_guard().await?;
    let found = pool
        .read(async move |connection| {
            database::queries::nix_cache_machines::find_nar(connection, &cache, &machine, &hash)
                .await
        })
        .await?;
    crate::nix_cache::open_found_nar(reader, guard, found, mode).await
}
