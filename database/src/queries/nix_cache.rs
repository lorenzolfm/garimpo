use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

impl diesel::query_source::TableNotEqual<crate::schema::nix_caches::table>
    for crate::schema::nix_cache_narinfos::table
{
}

impl diesel::query_source::TableNotEqual<crate::schema::nix_cache_nars::table>
    for crate::schema::nix_cache_narinfos::table
{
}

impl diesel::query_source::TableNotEqual<crate::schema::nix_cache_narinfos::table>
    for crate::schema::nix_caches::table
{
}

impl diesel::query_source::TableNotEqual<crate::schema::nix_cache_nars::table>
    for crate::schema::nix_caches::table
{
}

impl diesel::query_source::TableNotEqual<crate::schema::nix_cache_narinfos::table>
    for crate::schema::nix_cache_nars::table
{
}

impl diesel::query_source::TableNotEqual<crate::schema::nix_caches::table>
    for crate::schema::nix_cache_nars::table
{
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::nix_caches, check_for_backend(diesel::pg::Pg))]
pub struct NixCacheRow {
    pub id: crate::types::NixCacheId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::nix_cache::NixCacheName,
    pub signing_key_ciphertext: crate::types::SealedBytea<seal::Sensitive>,
    pub signing_public_key: crate::types::nix_cache::Ed25519PublicKey,
    pub priority: crate::types::PositiveInteger,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::nix_cache_nars, check_for_backend(diesel::pg::Pg))]
pub struct NixCacheNarRow {
    pub id: crate::types::NixCacheNarId,
    pub nar_sha256: crate::types::Sha256Digest,
    pub nar_size: crate::types::PositiveBigint,
    pub file_sha256: crate::types::Sha256Digest,
    pub file_size: crate::types::PositiveBigint,
    pub compression: crate::types::nix_cache::NixNarCompression,
    pub created_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::nix_cache_narinfos, check_for_backend(diesel::pg::Pg))]
pub struct NixCacheNarinfoRow {
    pub id: crate::types::NixCacheNarinfoId,
    pub cache_id: crate::types::NixCacheId,
    pub nar_id: crate::types::NixCacheNarId,
    pub store_hash: crate::types::nix_cache::NixStoreHash,
    pub store_path: crate::types::nix_cache::NixStorePath,
    pub deriver: Option<crate::types::nix_cache::NixDeriverName>,
    pub references_basenames: crate::types::nix_cache::NixReferences,
    pub signatures: crate::types::nix_cache::NixSignatures,
    pub ca: Option<crate::types::nix_cache::NixCa>,
    pub created_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::nix_cache_narinfos, check_for_backend(diesel::pg::Pg))]
pub struct NarinfoRecord {
    #[diesel(embed)]
    pub cache: NixCacheRow,
    #[diesel(embed)]
    pub nar: NixCacheNarRow,
    #[diesel(embed)]
    pub narinfo: NixCacheNarinfoRow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordNarinfoInput {
    pub cache_id: crate::types::NixCacheId,
    pub store_path: crate::types::nix_cache::NixStorePath,
    pub nar_sha256: crate::types::Sha256Digest,
    pub nar_size: crate::types::PositiveBigint,
    pub file_sha256: crate::types::Sha256Digest,
    pub file_size: crate::types::PositiveBigint,
    pub compression: crate::types::nix_cache::NixNarCompression,
    pub deriver: Option<crate::types::nix_cache::NixDeriverName>,
    pub references_basenames: crate::types::nix_cache::NixReferences,
    pub signatures: crate::types::nix_cache::NixSignatures,
    pub ca: Option<crate::types::nix_cache::NixCa>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum RecordNarinfoOutcome {
    Inserted,
    AlreadyPresent,
    NarMetadataMismatch,
}

fn map_unique_to_retry(constraint: &'static str, error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) if info.constraint_name() == Some(constraint) => {
            crate::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::SerializationFailure,
                info,
            ))
        },
        other => other,
    }
}

pub async fn find_cache_by_name(
    connection: &mut crate::ReadConnection<'_>,
    name: &crate::types::nix_cache::NixCacheName,
) -> Result<Option<NixCacheRow>, crate::Error> {
    crate::schema::nix_caches::table
        .filter(crate::schema::nix_caches::name.eq(name))
        .select(NixCacheRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_or_create_cache(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::nix_cache::NixCacheName,
    signing_key_ciphertext: &crate::types::SealedBytea<seal::Sensitive>,
    signing_public_key: crate::types::nix_cache::Ed25519PublicKey,
    priority: crate::types::PositiveInteger,
) -> Result<NixCacheRow, crate::Error> {
    let existing: Option<NixCacheRow> = crate::schema::nix_caches::table
        .filter(crate::schema::nix_caches::name.eq(name))
        .select(NixCacheRow::as_select())
        .load_at_most_one(connection)
        .await?;
    if let Some(cache) = existing {
        return Ok(cache);
    }
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    diesel::insert_into(crate::schema::nix_caches::table)
        .values((
            crate::schema::nix_caches::public_id.eq(public_id),
            crate::schema::nix_caches::name.eq(name),
            crate::schema::nix_caches::signing_key_ciphertext.eq(signing_key_ciphertext),
            crate::schema::nix_caches::signing_public_key.eq(signing_public_key),
            crate::schema::nix_caches::priority.eq(priority),
            crate::schema::nix_caches::created_at.eq(now),
            crate::schema::nix_caches::updated_at.eq(now),
        ))
        .returning(NixCacheRow::as_returning())
        .get_one(connection)
        .await
        .map_err(|error| map_unique_to_retry("nix_caches_name_unique", error))
}

pub async fn find_narinfo(
    connection: &mut crate::ReadConnection<'_>,
    cache_name: &crate::types::nix_cache::NixCacheName,
    store_hash: &crate::types::nix_cache::NixStoreHash,
) -> Result<Option<NarinfoRecord>, crate::Error> {
    crate::schema::nix_cache_narinfos::table
        .inner_join(
            crate::schema::nix_caches::table
                .on(crate::schema::nix_cache_narinfos::cache_id.eq(crate::schema::nix_caches::id)),
        )
        .inner_join(
            crate::schema::nix_cache_nars::table.on(
                crate::schema::nix_cache_narinfos::nar_id.eq(crate::schema::nix_cache_nars::id),
            ),
        )
        .filter(crate::schema::nix_caches::name.eq(cache_name))
        .filter(crate::schema::nix_cache_narinfos::store_hash.eq(store_hash))
        .select(NarinfoRecord::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn find_nar_in_cache(
    connection: &mut crate::ReadConnection<'_>,
    cache_name: &crate::types::nix_cache::NixCacheName,
    nar_sha256: &crate::types::Sha256Digest,
) -> Result<Option<NixCacheNarRow>, crate::Error> {
    let referenced_in_cache =
        diesel::dsl::exists(
            crate::schema::nix_cache_narinfos::table
                .inner_join(crate::schema::nix_caches::table.on(
                    crate::schema::nix_cache_narinfos::cache_id.eq(crate::schema::nix_caches::id),
                ))
                .filter(crate::schema::nix_caches::name.eq(cache_name))
                .filter(
                    crate::schema::nix_cache_narinfos::nar_id.eq(crate::schema::nix_cache_nars::id),
                ),
        );
    crate::schema::nix_cache_nars::table
        .filter(crate::schema::nix_cache_nars::nar_sha256.eq(nar_sha256))
        .filter(referenced_in_cache)
        .select(NixCacheNarRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn find_nar_by_hash(
    connection: &mut crate::ReadConnection<'_>,
    nar_sha256: &crate::types::Sha256Digest,
) -> Result<Option<NixCacheNarRow>, crate::Error> {
    crate::schema::nix_cache_nars::table
        .filter(crate::schema::nix_cache_nars::nar_sha256.eq(nar_sha256))
        .select(NixCacheNarRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub const QUERY_MISSING_PATHS_MAX: u16 = 1_024;

const _: () = assert!(QUERY_MISSING_PATHS_MAX > 0);

pub async fn has_store_hash(
    connection: &mut crate::ReadConnection<'_>,
    cache_id: crate::types::NixCacheId,
    store_hash: &crate::types::nix_cache::NixStoreHash,
) -> Result<bool, crate::Error> {
    let found: Option<crate::types::NixCacheNarinfoId> = crate::schema::nix_cache_narinfos::table
        .filter(crate::schema::nix_cache_narinfos::cache_id.eq(cache_id))
        .filter(crate::schema::nix_cache_narinfos::store_hash.eq(store_hash))
        .select(crate::schema::nix_cache_narinfos::id)
        .load_at_most_one(connection)
        .await?;
    Ok(found.is_some())
}

pub async fn find_present_store_hashes(
    connection: &mut crate::ReadConnection<'_>,
    cache_name: &crate::types::nix_cache::NixCacheName,
    store_hashes: &[crate::types::nix_cache::NixStoreHash],
) -> Result<Vec<crate::types::nix_cache::NixStoreHash>, crate::Error> {
    assert!(store_hashes.len() <= usize::from(QUERY_MISSING_PATHS_MAX));
    if store_hashes.is_empty() {
        return Ok(Vec::new());
    }
    let present = crate::schema::nix_cache_narinfos::table
        .inner_join(
            crate::schema::nix_caches::table
                .on(crate::schema::nix_cache_narinfos::cache_id.eq(crate::schema::nix_caches::id)),
        )
        .filter(crate::schema::nix_caches::name.eq(cache_name))
        .filter(crate::schema::nix_cache_narinfos::store_hash.eq_any(store_hashes))
        .select(crate::schema::nix_cache_narinfos::store_hash)
        .load_at_most(connection, QUERY_MISSING_PATHS_MAX)
        .await?;
    assert!(present.len() <= store_hashes.len());
    Ok(present)
}

pub async fn record_narinfo(
    connection: &mut crate::WriteConnection<'_>,
    input: &RecordNarinfoInput,
) -> Result<RecordNarinfoOutcome, crate::Error> {
    let store_hash = input.store_path.store_hash();
    let existing_narinfo: Option<crate::types::NixCacheNarinfoId> =
        crate::schema::nix_cache_narinfos::table
            .filter(crate::schema::nix_cache_narinfos::cache_id.eq(input.cache_id))
            .filter(crate::schema::nix_cache_narinfos::store_hash.eq(&store_hash))
            .select(crate::schema::nix_cache_narinfos::id)
            .load_at_most_one(connection)
            .await?;
    if existing_narinfo.is_some() {
        return Ok(RecordNarinfoOutcome::AlreadyPresent);
    }
    let now = connection.now();
    let existing_nar: Option<NixCacheNarRow> = crate::schema::nix_cache_nars::table
        .filter(crate::schema::nix_cache_nars::nar_sha256.eq(input.nar_sha256))
        .select(NixCacheNarRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let nar_id = match existing_nar {
        Some(existing) => {
            if existing.nar_size != input.nar_size
                || existing.file_sha256 != input.file_sha256
                || existing.file_size != input.file_size
                || existing.compression != input.compression
            {
                return Ok(RecordNarinfoOutcome::NarMetadataMismatch);
            }
            existing.id
        },
        None => diesel::insert_into(crate::schema::nix_cache_nars::table)
            .values((
                crate::schema::nix_cache_nars::nar_sha256.eq(input.nar_sha256),
                crate::schema::nix_cache_nars::nar_size.eq(input.nar_size),
                crate::schema::nix_cache_nars::file_sha256.eq(input.file_sha256),
                crate::schema::nix_cache_nars::file_size.eq(input.file_size),
                crate::schema::nix_cache_nars::compression.eq(input.compression),
                crate::schema::nix_cache_nars::created_at.eq(now),
            ))
            .returning(crate::schema::nix_cache_nars::id)
            .get_one(connection)
            .await
            .map_err(|error| map_unique_to_retry("nix_cache_nars_nar_sha256_unique", error))?,
    };
    diesel::insert_into(crate::schema::nix_cache_narinfos::table)
        .values((
            crate::schema::nix_cache_narinfos::cache_id.eq(input.cache_id),
            crate::schema::nix_cache_narinfos::nar_id.eq(nar_id),
            crate::schema::nix_cache_narinfos::store_hash.eq(&store_hash),
            crate::schema::nix_cache_narinfos::store_path.eq(&input.store_path),
            crate::schema::nix_cache_narinfos::deriver.eq(&input.deriver),
            crate::schema::nix_cache_narinfos::references_basenames.eq(&input.references_basenames),
            crate::schema::nix_cache_narinfos::signatures.eq(&input.signatures),
            crate::schema::nix_cache_narinfos::ca.eq(&input.ca),
            crate::schema::nix_cache_narinfos::created_at.eq(now),
        ))
        .execute_one(connection)
        .await
        .map_err(|error| {
            map_unique_to_retry("nix_cache_narinfos_cache_store_hash_unique", error)
        })?;
    Ok(RecordNarinfoOutcome::Inserted)
}
