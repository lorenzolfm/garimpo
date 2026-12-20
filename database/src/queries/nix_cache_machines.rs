use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(
    crate::schema::nix_cache_machine_paths::table,
    crate::schema::nix_cache_machines::table
);
pair_not_equal!(crate::schema::nix_cache_machine_paths::table, crate::schema::nix_caches::table);
pair_not_equal!(
    crate::schema::nix_cache_machine_paths::table,
    crate::schema::nix_cache_nars::table
);
pair_not_equal!(crate::schema::nix_cache_machines::table, crate::schema::nix_caches::table);
pair_not_equal!(crate::schema::nix_cache_machines::table, crate::schema::nix_cache_nars::table);

pub const MACHINES_MAX: u16 = 64;

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::nix_cache_machines, check_for_backend(diesel::pg::Pg))]
pub struct Machine {
    pub id: crate::types::NixCacheMachineId,
    pub name: crate::types::WorkerName,
    pub public_key: crate::types::nix_cache::NixMachineKey,
    pub registered_at: time::OffsetDateTime,
    pub revoked_at: Option<time::OffsetDateTime>,
}

impl Machine {
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.revoked_at.is_none()
    }
}

pub async fn list(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<Machine>, crate::Error> {
    crate::schema::nix_cache_machines::table
        .order(crate::schema::nix_cache_machines::id.asc())
        .select(Machine::as_select())
        .load_at_most(connection, MACHINES_MAX)
        .await
}

pub async fn insert(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::WorkerName,
    public_key: &crate::types::nix_cache::NixMachineKey,
) -> Result<Machine, crate::Error> {
    let now = connection.now();
    diesel::insert_into(crate::schema::nix_cache_machines::table)
        .values((
            crate::schema::nix_cache_machines::name.eq(name),
            crate::schema::nix_cache_machines::public_key.eq(public_key),
            crate::schema::nix_cache_machines::registered_at.eq(now),
        ))
        .returning(Machine::as_returning())
        .get_one(connection)
        .await
}

pub async fn revoke(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::WorkerName,
) -> Result<bool, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::nix_cache_machines::table
            .filter(crate::schema::nix_cache_machines::name.eq(name))
            .filter(crate::schema::nix_cache_machines::revoked_at.is_null()),
    )
    .set(
        crate::schema::nix_cache_machines::revoked_at.eq(
            crate::queries::sql_functions::greatest_timestamptz(
                crate::schema::nix_cache_machines::registered_at,
                now,
            )
            .nullable(),
        ),
    )
    .execute_at_most_one(connection)
    .await
}

pub async fn find_present_store_hashes(
    connection: &mut crate::ReadConnection<'_>,
    cache_id: crate::types::NixCacheId,
    store_hashes: &[crate::types::nix_cache::NixStoreHash],
) -> Result<Vec<crate::types::nix_cache::NixStoreHash>, crate::Error> {
    assert!(store_hashes.len() <= usize::from(crate::queries::nix_cache::QUERY_MISSING_PATHS_MAX));
    if store_hashes.is_empty() {
        return Ok(Vec::new());
    }
    crate::schema::nix_cache_machine_paths::table
        .inner_join(
            crate::schema::nix_cache_machines::table
                .on(crate::schema::nix_cache_machine_paths::machine_id
                    .eq(crate::schema::nix_cache_machines::id)),
        )
        .filter(crate::schema::nix_cache_machines::revoked_at.is_null())
        .filter(crate::schema::nix_cache_machine_paths::cache_id.eq(cache_id))
        .filter(crate::schema::nix_cache_machine_paths::store_hash.eq_any(store_hashes))
        .select(crate::schema::nix_cache_machine_paths::store_hash)
        .distinct()
        .load_at_most(connection, crate::queries::nix_cache::QUERY_MISSING_PATHS_MAX)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathInput {
    pub machine_id: crate::types::NixCacheMachineId,
    pub cache_id: crate::types::NixCacheId,
    pub nar: crate::queries::nix_cache::NarInput,
    pub store_path: crate::types::nix_cache::NixStorePath,
    pub references_basenames: crate::types::nix_cache::NixReferences,
    pub signature: crate::types::nix_cache::NixSignature,
}

pub async fn record_path(
    connection: &mut crate::WriteConnection<'_>,
    input: &PathInput,
) -> Result<crate::queries::nix_cache::RecordNarinfoOutcome, crate::Error> {
    let store_hash = input.store_path.store_hash();
    let existing: Option<crate::types::NixCacheMachinePathId> =
        crate::schema::nix_cache_machine_paths::table
            .filter(crate::schema::nix_cache_machine_paths::cache_id.eq(input.cache_id))
            .filter(crate::schema::nix_cache_machine_paths::store_hash.eq(&store_hash))
            .filter(crate::schema::nix_cache_machine_paths::machine_id.eq(input.machine_id))
            .select(crate::schema::nix_cache_machine_paths::id)
            .load_at_most_one(connection)
            .await?;
    if existing.is_some() {
        return Ok(crate::queries::nix_cache::RecordNarinfoOutcome::AlreadyPresent);
    }
    let Some(nar_id) = crate::queries::nix_cache::ensure_nar(connection, &input.nar).await? else {
        return Ok(crate::queries::nix_cache::RecordNarinfoOutcome::NarMetadataMismatch);
    };
    let now = connection.now();
    diesel::insert_into(crate::schema::nix_cache_machine_paths::table)
        .values((
            crate::schema::nix_cache_machine_paths::machine_id.eq(input.machine_id),
            crate::schema::nix_cache_machine_paths::cache_id.eq(input.cache_id),
            crate::schema::nix_cache_machine_paths::nar_id.eq(nar_id),
            crate::schema::nix_cache_machine_paths::store_hash.eq(&store_hash),
            crate::schema::nix_cache_machine_paths::store_path.eq(&input.store_path),
            crate::schema::nix_cache_machine_paths::references_basenames
                .eq(&input.references_basenames),
            crate::schema::nix_cache_machine_paths::signature.eq(&input.signature),
            crate::schema::nix_cache_machine_paths::created_at.eq(now),
        ))
        .execute_one(connection)
        .await
        .map_err(|error| {
            crate::queries::nix_cache::map_unique_to_retry("nix_cache_machine_paths_unique", error)
        })?;
    Ok(crate::queries::nix_cache::RecordNarinfoOutcome::Inserted)
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::nix_cache_machine_paths, check_for_backend(diesel::pg::Pg))]
pub struct MachinePath {
    #[diesel(embed)]
    pub nar: crate::queries::nix_cache::NixCacheNarRow,
    pub store_path: crate::types::nix_cache::NixStorePath,
    pub references_basenames: crate::types::nix_cache::NixReferences,
    pub signature: crate::types::nix_cache::NixSignature,
}

pub async fn find_path(
    connection: &mut crate::ReadConnection<'_>,
    cache_name: &crate::types::nix_cache::NixCacheName,
    machine: &crate::types::WorkerName,
    store_hash: &crate::types::nix_cache::NixStoreHash,
) -> Result<Option<MachinePath>, crate::Error> {
    crate::schema::nix_cache_machine_paths::table
        .inner_join(
            crate::schema::nix_cache_machines::table
                .on(crate::schema::nix_cache_machine_paths::machine_id
                    .eq(crate::schema::nix_cache_machines::id)),
        )
        .inner_join(
            crate::schema::nix_caches::table
                .on(crate::schema::nix_cache_machine_paths::cache_id
                    .eq(crate::schema::nix_caches::id)),
        )
        .inner_join(crate::schema::nix_cache_nars::table.on(
            crate::schema::nix_cache_machine_paths::nar_id.eq(crate::schema::nix_cache_nars::id),
        ))
        .filter(crate::schema::nix_cache_machines::revoked_at.is_null())
        .filter(crate::schema::nix_cache_machines::name.eq(machine))
        .filter(crate::schema::nix_caches::name.eq(cache_name))
        .filter(crate::schema::nix_cache_machine_paths::store_hash.eq(store_hash))
        .select(MachinePath::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn find_nar(
    connection: &mut crate::ReadConnection<'_>,
    cache_name: &crate::types::nix_cache::NixCacheName,
    machine: &crate::types::WorkerName,
    nar_sha256: &crate::types::Sha256Digest,
) -> Result<Option<crate::queries::nix_cache::NixCacheNarRow>, crate::Error> {
    let published = diesel::dsl::exists(
        crate::schema::nix_cache_machine_paths::table
            .inner_join(
                crate::schema::nix_cache_machines::table
                    .on(crate::schema::nix_cache_machine_paths::machine_id
                        .eq(crate::schema::nix_cache_machines::id)),
            )
            .inner_join(crate::schema::nix_caches::table.on(
                crate::schema::nix_cache_machine_paths::cache_id.eq(crate::schema::nix_caches::id),
            ))
            .filter(crate::schema::nix_cache_machines::revoked_at.is_null())
            .filter(crate::schema::nix_cache_machines::name.eq(machine))
            .filter(crate::schema::nix_caches::name.eq(cache_name))
            .filter(
                crate::schema::nix_cache_machine_paths::nar_id
                    .eq(crate::schema::nix_cache_nars::id),
            ),
    );
    crate::schema::nix_cache_nars::table
        .filter(crate::schema::nix_cache_nars::nar_sha256.eq(nar_sha256))
        .filter(published)
        .select(crate::queries::nix_cache::NixCacheNarRow::as_select())
        .load_at_most_one(connection)
        .await
}
