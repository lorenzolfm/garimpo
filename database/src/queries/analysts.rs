use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LIST_LIMIT_MAX: u16 = 100;
pub const PAIRING_TTL: time::Duration = time::Duration::minutes(15);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analysts)]
pub struct Analyst {
    pub id: crate::types::AnalystId,
    pub name: crate::types::analyses::AnalystName,
    pub created_at: time::OffsetDateTime,
    pub pairing_expires_at: time::OffsetDateTime,
    pub paired_at: Option<time::OffsetDateTime>,
    pub last_seen_at: Option<time::OffsetDateTime>,
    pub revoked_at: Option<time::OffsetDateTime>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateAnalystOutcome {
    Created(Analyst),
    NameTaken,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairAnalystOutcome {
    Paired(Analyst),
    InvalidToken,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevokeAnalystOutcome {
    Revoked(Analyst),
    NotFound,
}

fn map_name_conflict(error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) if info.constraint_name() == Some("analysts_name_unique_active") => {
            crate::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::SerializationFailure,
                info,
            ))
        },
        other => other,
    }
}

pub async fn create(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::analyses::AnalystName,
    pairing: &crate::types::ci::CiTokenDigest,
) -> Result<CreateAnalystOutcome, crate::Error> {
    let taken: Option<crate::types::AnalystId> = crate::schema::analysts::table
        .filter(crate::schema::analysts::name.eq(name))
        .filter(crate::schema::analysts::revoked_at.is_null())
        .select(crate::schema::analysts::id)
        .load_at_most_one(connection)
        .await?;
    if taken.is_some() {
        return Ok(CreateAnalystOutcome::NameTaken);
    }
    let now = connection.now();
    let row: Analyst = diesel::insert_into(crate::schema::analysts::table)
        .values((
            crate::schema::analysts::name.eq(name),
            crate::schema::analysts::pairing_sha256.eq(Some(pairing)),
            crate::schema::analysts::pairing_expires_at.eq(now.get() + PAIRING_TTL),
            crate::schema::analysts::created_at.eq(now),
        ))
        .returning(Analyst::as_returning())
        .get_one(connection)
        .await
        .map_err(map_name_conflict)?;
    Ok(CreateAnalystOutcome::Created(row))
}

pub async fn pair(
    connection: &mut crate::WriteConnection<'_>,
    pairing: &crate::types::ci::CiTokenDigest,
    token: &crate::types::ci::CiTokenDigest,
) -> Result<PairAnalystOutcome, crate::Error> {
    let now = connection.now();
    let paired: Option<Analyst> = diesel::update(
        crate::schema::analysts::table
            .filter(crate::schema::analysts::pairing_sha256.eq(Some(pairing)))
            .filter(crate::schema::analysts::pairing_expires_at.gt(now)),
    )
    .set((
        crate::schema::analysts::pairing_sha256.eq(None::<crate::types::ci::CiTokenDigest>),
        crate::schema::analysts::token_sha256.eq(Some(token)),
        crate::schema::analysts::paired_at.eq(Some(now.get())),
        crate::schema::analysts::last_seen_at.eq(Some(now.get())),
    ))
    .returning(Analyst::as_returning())
    .get_at_most_one(connection)
    .await?;
    Ok(paired.map_or(PairAnalystOutcome::InvalidToken, PairAnalystOutcome::Paired))
}

pub async fn authenticate(
    connection: &mut crate::ReadConnection<'_>,
    token: &crate::types::ci::CiTokenDigest,
) -> Result<Option<Analyst>, crate::Error> {
    crate::schema::analysts::table
        .filter(crate::schema::analysts::token_sha256.eq(Some(token)))
        .filter(crate::schema::analysts::revoked_at.is_null())
        .select(Analyst::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn seen(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::AnalystId,
) -> Result<bool, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::analysts::table
            .filter(crate::schema::analysts::id.eq(id))
            .filter(crate::schema::analysts::token_sha256.is_not_null()),
    )
    .set(crate::schema::analysts::last_seen_at.eq(Some(now.get())))
    .execute_at_most_one(connection)
    .await
}

pub async fn last_seen_at(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Option<time::OffsetDateTime>, crate::Error> {
    crate::schema::analysts::table
        .filter(crate::schema::analysts::revoked_at.is_null())
        .select(diesel::dsl::max(crate::schema::analysts::last_seen_at))
        .load_one(connection)
        .await
}

pub async fn list(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<Analyst>, crate::Error> {
    const LIMIT: std::num::NonZeroU16 = std::num::NonZeroU16::new(LIST_LIMIT_MAX).unwrap();
    crate::schema::analysts::table
        .order(crate::schema::analysts::id.desc())
        .select(Analyst::as_select())
        .load_up_to(connection, LIMIT)
        .await
}

pub async fn revoke_by_name(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::analyses::AnalystName,
) -> Result<RevokeAnalystOutcome, crate::Error> {
    let now = connection.now();
    let revoked: Option<Analyst> = diesel::update(
        crate::schema::analysts::table
            .filter(crate::schema::analysts::name.eq(name))
            .filter(crate::schema::analysts::revoked_at.is_null()),
    )
    .set((
        crate::schema::analysts::pairing_sha256.eq(None::<crate::types::ci::CiTokenDigest>),
        crate::schema::analysts::token_sha256.eq(None::<crate::types::ci::CiTokenDigest>),
        crate::schema::analysts::revoked_at.eq(Some(now.get())),
    ))
    .returning(Analyst::as_returning())
    .get_at_most_one(connection)
    .await?;
    let Some(revoked) = revoked else {
        return Ok(RevokeAnalystOutcome::NotFound);
    };
    if let Some(held) = crate::queries::analyses::held_by(connection, revoked.id).await? {
        crate::queries::analyses::give_back(
            connection,
            &held,
            crate::queries::analyses::Return::Unused,
        )
        .await?;
    }
    Ok(RevokeAnalystOutcome::Revoked(revoked))
}
