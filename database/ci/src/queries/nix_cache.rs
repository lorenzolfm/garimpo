use crate::Run as _;
use diesel::PgExpressionMethods as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::nix_caches)]
pub struct NixCacheRow {
    pub id: crate::types::NixCacheId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::nix_cache::NixCacheName,
    pub signing_key_ciphertext: crate::types::SealedBytea<seal::Sensitive>,
    pub signing_public_key: crate::types::nix_cache::Ed25519PublicKey,
    pub priority: crate::types::PositiveInteger,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
    pub upstream_public_keys: Option<crate::types::nix_cache::NixUpstreamKeys>,
}

impl NixCacheRow {
    #[must_use]
    pub fn upstream_keys(&self) -> std::borrow::Cow<'_, crate::types::nix_cache::NixUpstreamKeys> {
        self.upstream_public_keys.as_ref().map_or_else(
            || std::borrow::Cow::Owned(crate::types::nix_cache::NixUpstreamKeys::nixos()),
            std::borrow::Cow::Borrowed,
        )
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::nix_cache_nars)]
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
#[diesel(table_name = crate::schema::nix_cache_narinfos)]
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
#[diesel(table_name = crate::schema::nix_cache_narinfos)]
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

pub(super) fn map_unique_to_retry(constraint: &'static str, error: crate::Error) -> crate::Error {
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

pub async fn set_upstream_keys(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::nix_cache::NixCacheName,
    keys: &crate::types::nix_cache::NixUpstreamKeys,
) -> Result<bool, crate::Error> {
    let Some(cache) = find_cache_by_name(connection, name).await? else {
        return Ok(false);
    };
    if cache.upstream_public_keys.as_ref() == Some(keys) {
        return Ok(true);
    }
    let now = connection.now();
    diesel::update(
        crate::schema::nix_caches::table.filter(crate::schema::nix_caches::id.eq(cache.id)),
    )
    .set((
        crate::schema::nix_caches::upstream_public_keys.eq(keys),
        crate::schema::nix_caches::updated_at.eq(
            database_schema::sql_functions::greatest_timestamptz(
                crate::schema::nix_caches::updated_at,
                now,
            ),
        ),
    ))
    .execute_one(connection)
    .await?;
    let narinfos = crate::schema::nix_cache_narinfos::table
        .filter(crate::schema::nix_cache_narinfos::cache_id.eq(cache.id))
        .select(crate::schema::nix_cache_narinfos::id);
    diesel::delete(
        crate::schema::nix_cache_upstream_paths::table
            .filter(crate::schema::nix_cache_upstream_paths::narinfo_id.eq_any(narinfos)),
    )
    .execute_any(connection)
    .await?;
    Ok(true)
}

pub const UPSTREAM_PAGE: std::num::NonZeroU16 = std::num::NonZeroU16::new(256).unwrap();

pub async fn unmarked_signed_narinfos(
    connection: &mut crate::ReadConnection<'_>,
    after: Option<crate::types::NixCacheNarinfoId>,
) -> Result<crate::Page<NarinfoRecord>, crate::Error> {
    let marked = diesel::dsl::exists(
        crate::schema::nix_cache_upstream_paths::table.filter(
            crate::schema::nix_cache_upstream_paths::narinfo_id
                .eq(crate::schema::nix_cache_narinfos::id),
        ),
    );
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
        .filter(crate::schema::nix_cache_narinfos::id.gt(after.as_deref().copied().unwrap_or(0)))
        .filter(
            crate::schema::nix_cache_narinfos::signatures
                .ne(crate::types::nix_cache::NixSignatures::empty()),
        )
        .filter(
            crate::schema::nix_caches::upstream_public_keys
                .is_distinct_from(crate::types::nix_cache::NixUpstreamKeys::empty()),
        )
        .filter(diesel::dsl::not(marked))
        .order(crate::schema::nix_cache_narinfos::id.asc())
        .select(NarinfoRecord::as_select())
        .load_page(connection, UPSTREAM_PAGE)
        .await
}

#[derive(Debug, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::nix_cache_narinfos)]
struct NarinfoUpstreamKeys {
    id: crate::types::NixCacheNarinfoId,
    #[diesel(select_expression = crate::schema::nix_caches::upstream_public_keys)]
    upstream_public_keys: Option<crate::types::nix_cache::NixUpstreamKeys>,
}

pub async fn mark_upstream(
    connection: &mut crate::WriteConnection<'_>,
    verified: &[NarinfoRecord],
) -> Result<usize, crate::Error> {
    assert!(verified.len() <= usize::from(UPSTREAM_PAGE.get()));
    if verified.is_empty() {
        return Ok(0);
    }
    let ids: Vec<_> = verified.iter().map(|record| record.narinfo.id).collect();
    let current: Vec<NarinfoUpstreamKeys> = crate::schema::nix_cache_narinfos::table
        .inner_join(
            crate::schema::nix_caches::table
                .on(crate::schema::nix_cache_narinfos::cache_id.eq(crate::schema::nix_caches::id)),
        )
        .filter(crate::schema::nix_cache_narinfos::id.eq_any(&ids))
        .select(NarinfoUpstreamKeys::as_select())
        .load_at_most(connection, UPSTREAM_PAGE.get())
        .await?;
    let current: std::collections::BTreeMap<_, _> =
        current.into_iter().map(|row| (row.id, row.upstream_public_keys)).collect();
    let values: Vec<_> = verified
        .iter()
        .filter(|record| {
            current.get(&record.narinfo.id) == Some(&record.cache.upstream_public_keys)
        })
        .map(|record| crate::schema::nix_cache_upstream_paths::narinfo_id.eq(record.narinfo.id))
        .collect();
    if values.is_empty() {
        return Ok(0);
    }
    let count = values.len();
    diesel::insert_into(crate::schema::nix_cache_upstream_paths::table)
        .values(values)
        .on_conflict_do_nothing()
        .execute_at_most(connection, count)
        .await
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

pub async fn find_nars_by_hashes(
    connection: &mut crate::ReadConnection<'_>,
    hashes: &[crate::types::Sha256Digest],
) -> Result<Vec<NarInput>, crate::Error> {
    assert!(hashes.len() <= usize::from(QUERY_MISSING_PATHS_MAX));
    if hashes.is_empty() {
        return Ok(Vec::new());
    }
    let found = crate::schema::nix_cache_nars::table
        .filter(crate::schema::nix_cache_nars::nar_sha256.eq_any(hashes))
        .select(NarInput::as_select())
        .load_at_most(connection, QUERY_MISSING_PATHS_MAX)
        .await?;
    assert!(found.len() <= hashes.len());
    Ok(found)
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
    cache_id: crate::types::NixCacheId,
    store_hashes: &[crate::types::nix_cache::NixStoreHash],
) -> Result<Vec<crate::types::nix_cache::NixStoreHash>, crate::Error> {
    assert!(store_hashes.len() <= usize::from(QUERY_MISSING_PATHS_MAX));
    if store_hashes.is_empty() {
        return Ok(Vec::new());
    }
    let present = crate::schema::nix_cache_narinfos::table
        .filter(crate::schema::nix_cache_narinfos::cache_id.eq(cache_id))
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
    record_path(connection, input, None).await
}

pub async fn record_existing_narinfo(
    connection: &mut crate::WriteConnection<'_>,
    input: &RecordNarinfoInput,
) -> Result<Option<RecordNarinfoOutcome>, crate::Error> {
    if narinfo_present(connection, input).await? {
        return Ok(Some(RecordNarinfoOutcome::AlreadyPresent));
    }
    let nar_id = crate::schema::nix_cache_nars::table
        .filter(crate::schema::nix_cache_nars::nar_sha256.eq(input.nar_sha256))
        .filter(crate::schema::nix_cache_nars::nar_size.eq(input.nar_size))
        .filter(crate::schema::nix_cache_nars::file_sha256.eq(input.file_sha256))
        .filter(crate::schema::nix_cache_nars::file_size.eq(input.file_size))
        .filter(crate::schema::nix_cache_nars::compression.eq(input.compression))
        .select(crate::schema::nix_cache_nars::id)
        .for_key_share()
        .load_at_most_one(connection)
        .await?;
    let Some(nar_id) = nar_id else {
        return Ok(None);
    };
    insert_narinfo(connection, input, nar_id).await.map(Some)
}

pub async fn stage_upload(
    connection: &mut crate::WriteConnection<'_>,
    input: &RecordNarinfoInput,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<RecordNarinfoOutcome, crate::Error> {
    let outcome = record_path(connection, input, Some((job_id, lease_id))).await?;
    if outcome != RecordNarinfoOutcome::NarMetadataMismatch {
        remember_paths(
            connection,
            job_id,
            lease_id,
            input.cache_id,
            &[input.store_path.store_hash()],
        )
        .await?;
    }
    Ok(outcome)
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::nix_cache_nars)]
pub struct NarInput {
    pub nar_sha256: crate::types::Sha256Digest,
    pub nar_size: crate::types::PositiveBigint,
    pub file_sha256: crate::types::Sha256Digest,
    pub file_size: crate::types::PositiveBigint,
    pub compression: crate::types::nix_cache::NixNarCompression,
}

pub(super) async fn ensure_nar(
    connection: &mut crate::WriteConnection<'_>,
    nar: &NarInput,
) -> Result<Option<crate::types::NixCacheNarId>, crate::Error> {
    let now = connection.now();
    let existing_nar: Option<NixCacheNarRow> = crate::schema::nix_cache_nars::table
        .filter(crate::schema::nix_cache_nars::nar_sha256.eq(nar.nar_sha256))
        .select(NixCacheNarRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let nar_id = match existing_nar {
        Some(existing) => {
            if existing.nar_size != nar.nar_size
                || existing.file_sha256 != nar.file_sha256
                || existing.file_size != nar.file_size
                || existing.compression != nar.compression
            {
                return Ok(None);
            }
            existing.id
        },
        None => diesel::insert_into(crate::schema::nix_cache_nars::table)
            .values((
                crate::schema::nix_cache_nars::nar_sha256.eq(nar.nar_sha256),
                crate::schema::nix_cache_nars::nar_size.eq(nar.nar_size),
                crate::schema::nix_cache_nars::file_sha256.eq(nar.file_sha256),
                crate::schema::nix_cache_nars::file_size.eq(nar.file_size),
                crate::schema::nix_cache_nars::compression.eq(nar.compression),
                crate::schema::nix_cache_nars::created_at.eq(now),
            ))
            .returning(crate::schema::nix_cache_nars::id)
            .get_one(connection)
            .await
            .map_err(|error| map_unique_to_retry("nix_cache_nars_nar_sha256_unique", error))?,
    };
    Ok(Some(nar_id))
}

async fn narinfo_present(
    connection: &mut crate::WriteConnection<'_>,
    input: &RecordNarinfoInput,
) -> Result<bool, crate::Error> {
    let store_hash = input.store_path.store_hash();
    let existing_narinfo: Option<crate::types::NixCacheNarinfoId> =
        crate::schema::nix_cache_narinfos::table
            .filter(crate::schema::nix_cache_narinfos::cache_id.eq(input.cache_id))
            .filter(crate::schema::nix_cache_narinfos::store_hash.eq(&store_hash))
            .select(crate::schema::nix_cache_narinfos::id)
            .load_at_most_one(connection)
            .await?;
    Ok(existing_narinfo.is_some())
}

async fn record_path(
    connection: &mut crate::WriteConnection<'_>,
    input: &RecordNarinfoInput,
    stage: Option<(crate::types::JobId, crate::types::LeaseId)>,
) -> Result<RecordNarinfoOutcome, crate::Error> {
    if narinfo_present(connection, input).await? {
        return Ok(RecordNarinfoOutcome::AlreadyPresent);
    }
    let Some(nar_id) = ensure_nar(
        connection,
        &NarInput {
            nar_sha256: input.nar_sha256,
            nar_size: input.nar_size,
            file_sha256: input.file_sha256,
            file_size: input.file_size,
            compression: input.compression,
        },
    )
    .await?
    else {
        return Ok(RecordNarinfoOutcome::NarMetadataMismatch);
    };
    if let Some((job_id, lease_id)) = stage {
        let store_hash = input.store_path.store_hash();
        let inserted = diesel::insert_into(crate::schema::nix_cache_uploads::table)
            .values((
                crate::schema::nix_cache_uploads::job_id.eq(job_id),
                crate::schema::nix_cache_uploads::lease_id.eq(lease_id),
                crate::schema::nix_cache_uploads::cache_id.eq(input.cache_id),
                crate::schema::nix_cache_uploads::nar_id.eq(nar_id),
                crate::schema::nix_cache_uploads::store_hash.eq(&store_hash),
                crate::schema::nix_cache_uploads::store_path.eq(&input.store_path),
                crate::schema::nix_cache_uploads::deriver.eq(&input.deriver),
                crate::schema::nix_cache_uploads::references_basenames
                    .eq(&input.references_basenames),
                crate::schema::nix_cache_uploads::signatures.eq(&input.signatures),
                crate::schema::nix_cache_uploads::ca.eq(&input.ca),
            ))
            .on_conflict_do_nothing()
            .execute_at_most_one(connection)
            .await?;
        return Ok(if inserted {
            RecordNarinfoOutcome::Inserted
        } else {
            RecordNarinfoOutcome::AlreadyPresent
        });
    }
    insert_narinfo(connection, input, nar_id).await
}

async fn insert_narinfo(
    connection: &mut crate::WriteConnection<'_>,
    input: &RecordNarinfoInput,
    nar_id: crate::types::NixCacheNarId,
) -> Result<RecordNarinfoOutcome, crate::Error> {
    let store_hash = input.store_path.store_hash();
    let now = connection.now();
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

pub async fn lock_job(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<Option<crate::queries::ci_runs::JobCheckContext>, crate::Error> {
    let locked: Option<crate::types::JobId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .select(crate::schema::jobs::id)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    if locked.is_none() {
        return Ok(None);
    }
    crate::queries::ci_runs::get_job_check_context(connection, job_id).await
}

pub async fn remember_paths(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    cache_id: crate::types::NixCacheId,
    hashes: &[crate::types::nix_cache::NixStoreHash],
) -> Result<(), crate::Error> {
    assert!(hashes.len() <= usize::from(QUERY_MISSING_PATHS_MAX));
    if hashes.is_empty() {
        return Ok(());
    }
    let values: Vec<_> = hashes
        .iter()
        .map(|hash| {
            (
                crate::schema::nix_cache_job_paths::job_id.eq(job_id),
                crate::schema::nix_cache_job_paths::lease_id.eq(lease_id),
                crate::schema::nix_cache_job_paths::cache_id.eq(cache_id),
                crate::schema::nix_cache_job_paths::store_hash.eq(hash),
            )
        })
        .collect();
    diesel::insert_into(crate::schema::nix_cache_job_paths::table)
        .values(values)
        .on_conflict_do_nothing()
        .execute_at_most(connection, hashes.len())
        .await?;
    Ok(())
}

pub async fn staged_hashes(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    cache_id: crate::types::NixCacheId,
    hashes: &[crate::types::nix_cache::NixStoreHash],
) -> Result<Vec<crate::types::nix_cache::NixStoreHash>, crate::Error> {
    assert!(hashes.len() <= usize::from(QUERY_MISSING_PATHS_MAX));
    crate::schema::nix_cache_uploads::table
        .filter(crate::schema::nix_cache_uploads::job_id.eq(job_id))
        .filter(crate::schema::nix_cache_uploads::lease_id.eq(lease_id))
        .filter(crate::schema::nix_cache_uploads::cache_id.eq(cache_id))
        .filter(crate::schema::nix_cache_uploads::store_hash.eq_any(hashes))
        .select(crate::schema::nix_cache_uploads::store_hash)
        .load_at_most(connection, QUERY_MISSING_PATHS_MAX)
        .await
}

pub async fn touch_nar(
    connection: &mut crate::WriteConnection<'_>,
    nar_id: crate::types::NixCacheNarId,
) -> Result<(), crate::Error> {
    let now = connection.now();
    diesel::insert_into(crate::schema::nix_cache_access::table)
        .values((
            crate::schema::nix_cache_access::nar_id.eq(nar_id),
            crate::schema::nix_cache_access::accessed_at.eq(now),
        ))
        .on_conflict(crate::schema::nix_cache_access::nar_id)
        .do_update()
        .set(crate::schema::nix_cache_access::accessed_at.eq(
            database_schema::sql_functions::greatest_timestamptz(
                crate::schema::nix_cache_access::accessed_at,
                now,
            ),
        ))
        .execute_one(connection)
        .await
}

mod sql {
    #[derive(diesel::sql_types::SqlType, diesel::query_builder::QueryId)]
    #[diesel(postgres_type(oid = 2278, array_oid = 0))]
    pub struct Void;

    #[diesel::expression::functions::declare_sql_function]
    extern "SQL" {
        fn publish_nix_cache_uploads(
            completed_job: diesel::sql_types::BigInt,
            completed_lease: diesel::sql_types::BigInt,
            finished: diesel::sql_types::Timestamptz,
        ) -> Void;

        fn nix_cache_machine_bytes() -> diesel::sql_types::BigInt;

        fn prune_nix_cache_machine_paths(
            cutoff: diesel::sql_types::Timestamptz,
            max_bytes: diesel::sql_types::BigInt,
        ) -> diesel::sql_types::BigInt;

        fn nix_cache_bytes(at_time: diesel::sql_types::Timestamptz) -> diesel::sql_types::BigInt;

        fn prune_nix_cache(
            at_time: diesel::sql_types::Timestamptz,
            cutoff: diesel::sql_types::Timestamptz,
            max_bytes: diesel::sql_types::BigInt,
            batch_size: diesel::sql_types::Integer,
        ) -> crate::schema::sql_types::Sha256;
    }
}

pub(super) async fn publish_uploads(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
) -> Result<(), crate::Error> {
    diesel::select(sql::publish_nix_cache_uploads(job_id, lease_id.get(), connection.now()))
        .execute_one(connection)
        .await
}

pub async fn cache_bytes(connection: &mut crate::ReadConnection<'_>) -> Result<i64, crate::Error> {
    let bytes = diesel::select(sql::nix_cache_bytes(connection.now())).load_one(connection).await?;
    assert!(bytes >= 0);
    Ok(bytes)
}

pub async fn machine_bytes(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<i64, crate::Error> {
    let bytes = diesel::select(sql::nix_cache_machine_bytes()).load_one(connection).await?;
    assert!(bytes >= 0);
    Ok(bytes)
}

pub async fn prune_machine_paths(
    connection: &mut crate::WriteConnection<'_>,
    max_age: time::Duration,
    max_bytes: i64,
) -> Result<i64, crate::Error> {
    assert!(max_bytes >= 0);
    let cutoff = connection.now().get().saturating_sub(max_age);
    let removed = diesel::select(sql::prune_nix_cache_machine_paths(cutoff, max_bytes))
        .load_one(connection)
        .await?;
    assert!(removed >= 0);
    Ok(removed)
}

pub const PRUNE_BATCH: u16 = 1024;

pub async fn prune(
    connection: &mut crate::WriteConnection<'_>,
    max_age: time::Duration,
    max_bytes: i64,
) -> Result<Vec<crate::types::Sha256Digest>, crate::Error> {
    let now = connection.now().get();
    diesel::select(sql::prune_nix_cache(
        now,
        now.saturating_sub(max_age),
        max_bytes,
        i32::from(PRUNE_BATCH),
    ))
    .load_at_most(connection, PRUNE_BATCH)
    .await
}

pub async fn known_nars(
    connection: &mut crate::ReadConnection<'_>,
    hashes: &[crate::types::Sha256Digest],
) -> Result<Vec<crate::types::Sha256Digest>, crate::Error> {
    assert!(hashes.len() <= usize::from(PRUNE_BATCH));
    crate::schema::nix_cache_nars::table
        .filter(crate::schema::nix_cache_nars::nar_sha256.eq_any(hashes))
        .select(crate::schema::nix_cache_nars::nar_sha256)
        .load_at_most(connection, PRUNE_BATCH)
        .await
}
