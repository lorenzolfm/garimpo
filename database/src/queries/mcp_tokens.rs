use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LIST_LIMIT_MAX: u16 = 200;

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::mcp_tokens)]
pub struct McpTokenRow {
    pub id: crate::types::McpTokenId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::mcp::McpTokenName,
    pub scope: crate::types::mcp::McpTokenScope,
    pub created_at: time::OffsetDateTime,
    pub expires_at: time::OffsetDateTime,
    pub revoked_at: Option<time::OffsetDateTime>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::mcp_tokens)]
pub struct AuthenticatedMcpToken {
    pub id: crate::types::McpTokenId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::mcp::McpTokenName,
    pub scope: crate::types::mcp::McpTokenScope,
    pub expires_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpTokenStatus {
    Active,
    Expired,
    Revoked { at: time::OffsetDateTime },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpTokenListing {
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::mcp::McpTokenName,
    pub scope: crate::types::mcp::McpTokenScope,
    pub created_at: time::OffsetDateTime,
    pub expires_at: time::OffsetDateTime,
    pub status: McpTokenStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CreateMcpTokenOutcome {
    Created(McpTokenRow),
    NameTaken,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::mcp_tokens)]
pub struct RevokedMcpToken {
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::mcp::McpTokenName,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RevokeMcpTokenOutcome {
    Revoked(RevokedMcpToken),
    NotFound,
}

fn map_name_conflict(error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) if info.constraint_name() == Some("mcp_tokens_name_unique_active") => {
            crate::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::SerializationFailure,
                info,
            ))
        },
        other => other,
    }
}

pub async fn active_name_exists(
    connection: &mut crate::ReadConnection<'_>,
    name: &crate::types::mcp::McpTokenName,
) -> Result<bool, crate::Error> {
    let found: Option<crate::types::McpTokenId> = crate::schema::mcp_tokens::table
        .filter(crate::schema::mcp_tokens::name.eq(name))
        .filter(crate::schema::mcp_tokens::revoked_at.is_null())
        .select(crate::schema::mcp_tokens::id)
        .load_at_most_one(connection)
        .await?;
    Ok(found.is_some())
}

pub async fn create(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::mcp::McpTokenName,
    grant: crate::types::mcp::McpTokenGrant,
    digest: &crate::types::mcp::McpTokenDigest,
) -> Result<CreateMcpTokenOutcome, crate::Error> {
    let existing: Option<crate::types::McpTokenId> = crate::schema::mcp_tokens::table
        .filter(crate::schema::mcp_tokens::name.eq(name))
        .filter(crate::schema::mcp_tokens::revoked_at.is_null())
        .select(crate::schema::mcp_tokens::id)
        .load_at_most_one(connection)
        .await?;
    if existing.is_some() {
        return Ok(CreateMcpTokenOutcome::NameTaken);
    }
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    let expires_at = now.get() + grant.ttl().get();
    let row: McpTokenRow = diesel::insert_into(crate::schema::mcp_tokens::table)
        .values((
            crate::schema::mcp_tokens::public_id.eq(public_id),
            crate::schema::mcp_tokens::name.eq(name),
            crate::schema::mcp_tokens::scope.eq(grant.scope()),
            crate::schema::mcp_tokens::token_sha256.eq(Some(digest)),
            crate::schema::mcp_tokens::created_at.eq(now),
            crate::schema::mcp_tokens::expires_at.eq(expires_at),
            crate::schema::mcp_tokens::revoked_at.eq(Option::<time::OffsetDateTime>::None),
        ))
        .returning(McpTokenRow::as_returning())
        .get_one(connection)
        .await
        .map_err(map_name_conflict)?;
    Ok(CreateMcpTokenOutcome::Created(row))
}

pub async fn find_active_by_digest(
    connection: &mut crate::ReadConnection<'_>,
    digest: &crate::types::mcp::McpTokenDigest,
) -> Result<Option<AuthenticatedMcpToken>, crate::Error> {
    let now = connection.now();
    crate::schema::mcp_tokens::table
        .filter(crate::schema::mcp_tokens::token_sha256.eq(Some(digest)))
        .filter(crate::schema::mcp_tokens::revoked_at.is_null())
        .filter(crate::schema::mcp_tokens::expires_at.gt(now))
        .filter(crate::schema::mcp_tokens::scope.eq_any(crate::types::mcp::McpTokenScope::ALL))
        .select(AuthenticatedMcpToken::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list(
    connection: &mut crate::ReadConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<McpTokenListing>, crate::Error> {
    let now = connection.now().get();
    let capped = std::num::NonZeroU16::new(limit.get().min(LIST_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    let rows: Vec<McpTokenRow> = crate::schema::mcp_tokens::table
        .filter(crate::schema::mcp_tokens::scope.eq_any(crate::types::mcp::McpTokenScope::ALL))
        .select(McpTokenRow::as_select())
        .order(crate::schema::mcp_tokens::id.desc())
        .load_up_to(connection, capped)
        .await?;
    assert!(rows.len() <= usize::from(capped.get()));
    Ok(rows
        .into_iter()
        .map(|row| {
            let status = if let Some(at) = row.revoked_at {
                McpTokenStatus::Revoked { at }
            } else if row.expires_at <= now {
                McpTokenStatus::Expired
            } else {
                McpTokenStatus::Active
            };
            McpTokenListing {
                public_id: row.public_id,
                name: row.name,
                scope: row.scope,
                created_at: row.created_at,
                expires_at: row.expires_at,
                status,
            }
        })
        .collect())
}

pub async fn revoke_by_name(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::mcp::McpTokenName,
) -> Result<RevokeMcpTokenOutcome, crate::Error> {
    let now = connection.now();
    let updated: Option<RevokedMcpToken> = diesel::update(
        crate::schema::mcp_tokens::table
            .filter(crate::schema::mcp_tokens::name.eq(name))
            .filter(crate::schema::mcp_tokens::revoked_at.is_null()),
    )
    .set((
        crate::schema::mcp_tokens::revoked_at.eq(Some(now.get())),
        crate::schema::mcp_tokens::token_sha256
            .eq(Option::<crate::types::mcp::McpTokenDigest>::None),
    ))
    .returning(RevokedMcpToken::as_returning())
    .get_at_most_one(connection)
    .await?;
    Ok(match updated {
        Some(row) => RevokeMcpTokenOutcome::Revoked(row),
        None => RevokeMcpTokenOutcome::NotFound,
    })
}
