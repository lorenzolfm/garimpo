use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::mcp_tokens::table, crate::schema::projects::table);

pub const LIST_LIMIT_MAX: u16 = 200;

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::mcp_tokens, check_for_backend(diesel::pg::Pg))]
pub struct McpTokenRow {
    pub id: crate::types::McpTokenId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::mcp::McpTokenName,
    pub scope: crate::types::mcp::McpTokenScope,
    pub created_at: time::OffsetDateTime,
    pub expires_at: time::OffsetDateTime,
    pub revoked_at: Option<time::OffsetDateTime>,
    pub project_id: Option<crate::types::ProjectId>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::mcp_tokens, check_for_backend(diesel::pg::Pg))]
struct ActiveToken {
    id: crate::types::McpTokenId,
    public_id: crate::types::Uuidv7,
    name: crate::types::mcp::McpTokenName,
    scope: crate::types::mcp::McpTokenScope,
    expires_at: time::OffsetDateTime,
    project_id: Option<crate::types::ProjectId>,
    analysis_id: Option<crate::types::AnalysisId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedMcpToken {
    pub id: crate::types::McpTokenId,
    pub public_id: crate::types::Uuidv7,
    pub name: crate::types::mcp::McpTokenName,
    pub scope: crate::types::mcp::McpTokenScope,
    pub expires_at: time::OffsetDateTime,
    project_id: Option<crate::types::ProjectId>,
    pub loop_reads: Option<crate::queries::loops::LoopReads>,
}

impl AuthenticatedMcpToken {
    #[must_use]
    pub fn reach(&self) -> crate::types::mcp::McpTokenReach {
        match (self.scope, self.project_id) {
            (crate::types::mcp::McpTokenScope::Analyst, Some(project)) => {
                crate::types::mcp::McpTokenReach::OneProject(project)
            },
            (
                crate::types::mcp::McpTokenScope::Read | crate::types::mcp::McpTokenScope::Write,
                None,
            ) => crate::types::mcp::McpTokenReach::EveryProject,
            _ => unreachable!("mcp_tokens_analyst_has_one_project pairs the scope and a project"),
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(check_for_backend(diesel::pg::Pg))]
struct TokenWithProject {
    #[diesel(embed)]
    row: McpTokenRow,
    #[diesel(select_expression = crate::schema::projects::slug.nullable())]
    project_slug: Option<crate::types::ProjectSlug>,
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
    pub project_slug: Option<crate::types::ProjectSlug>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CreateMcpTokenOutcome {
    Created(McpTokenRow),
    NameTaken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RevokeMcpTokenOutcome {
    Revoked(McpTokenRow),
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
    grant: crate::types::mcp::McpTokenGrant<crate::types::ProjectId>,
    digest: &crate::types::mcp::McpTokenDigest,
) -> Result<CreateMcpTokenOutcome, crate::Error> {
    insert(connection, name, grant, digest, None).await
}

pub async fn create_for_analysis(
    connection: &mut crate::WriteConnection<'_>,
    analysis: &crate::queries::analyses::Analysis,
    ttl: crate::types::mcp::AnalystTokenTtl,
    digest: &crate::types::mcp::McpTokenDigest,
) -> Result<McpTokenRow, crate::Error> {
    let name = format!("analysis-{}-{}", *analysis.public_id, *analysis.attempts);
    let name = crate::types::mcp::McpTokenName::parse(name)
        .unwrap_or_else(|error| unreachable!("a uuid and a number are words: {error}"));
    let grant = crate::types::mcp::McpTokenGrant::Analyst { project: analysis.project_id, ttl };
    match insert(connection, &name, grant, digest, Some(analysis.id)).await? {
        CreateMcpTokenOutcome::Created(row) => Ok(row),
        CreateMcpTokenOutcome::NameTaken => {
            unreachable!("the token of an earlier attempt was revoked when the attempt ended")
        },
    }
}

pub async fn revoke_for_analysis(
    connection: &mut crate::WriteConnection<'_>,
    analysis_id: crate::types::AnalysisId,
) -> Result<Option<crate::types::McpTokenId>, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::mcp_tokens::table
            .filter(crate::schema::mcp_tokens::analysis_id.eq(Some(analysis_id)))
            .filter(crate::schema::mcp_tokens::revoked_at.is_null()),
    )
    .set((
        crate::schema::mcp_tokens::revoked_at.eq(Some(now.get())),
        crate::schema::mcp_tokens::token_sha256
            .eq(Option::<crate::types::mcp::McpTokenDigest>::None),
    ))
    .returning(crate::schema::mcp_tokens::id)
    .get_at_most_one(connection)
    .await
}

async fn insert(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::mcp::McpTokenName,
    grant: crate::types::mcp::McpTokenGrant<crate::types::ProjectId>,
    digest: &crate::types::mcp::McpTokenDigest,
    analysis_id: Option<crate::types::AnalysisId>,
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
    let project_id = match grant {
        crate::types::mcp::McpTokenGrant::Read { .. }
        | crate::types::mcp::McpTokenGrant::Write { .. } => None,
        crate::types::mcp::McpTokenGrant::Analyst { project, .. } => Some(project),
    };
    let row: McpTokenRow = diesel::insert_into(crate::schema::mcp_tokens::table)
        .values((
            crate::schema::mcp_tokens::public_id.eq(public_id),
            crate::schema::mcp_tokens::name.eq(name),
            crate::schema::mcp_tokens::scope.eq(grant.scope()),
            crate::schema::mcp_tokens::project_id.eq(project_id),
            crate::schema::mcp_tokens::analysis_id.eq(analysis_id),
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
    let found: Option<ActiveToken> = crate::schema::mcp_tokens::table
        .filter(crate::schema::mcp_tokens::token_sha256.eq(Some(digest)))
        .filter(crate::schema::mcp_tokens::revoked_at.is_null())
        .filter(crate::schema::mcp_tokens::expires_at.gt(now))
        .select(ActiveToken::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(token) = found else {
        return Ok(None);
    };
    assert!(token.expires_at > now.get());
    let loop_reads =
        match token.analysis_id {
            None => None,
            Some(analysis_id) => {
                crate::schema::analyses::table
                    .inner_join(crate::schema::loops::table.on(
                        crate::schema::analyses::loop_id.eq(crate::schema::loops::id.nullable()),
                    ))
                    .filter(crate::schema::analyses::id.eq(analysis_id))
                    .select(crate::queries::loops::LoopReads::as_select())
                    .load_at_most_one(connection)
                    .await?
            },
        };
    Ok(Some(AuthenticatedMcpToken {
        id: token.id,
        public_id: token.public_id,
        name: token.name,
        scope: token.scope,
        expires_at: token.expires_at,
        project_id: token.project_id,
        loop_reads,
    }))
}

pub async fn list(
    connection: &mut crate::ReadConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<McpTokenListing>, crate::Error> {
    let now = connection.now().get();
    let capped = std::num::NonZeroU16::new(limit.get().min(LIST_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    let rows: Vec<TokenWithProject> = crate::schema::mcp_tokens::table
        .left_join(crate::schema::projects::table)
        .filter(crate::schema::mcp_tokens::analysis_id.is_null())
        .select(TokenWithProject::as_select())
        .order(crate::schema::mcp_tokens::id.desc())
        .load_up_to(connection, capped)
        .await?;
    assert!(rows.len() <= usize::from(capped.get()));
    Ok(rows
        .into_iter()
        .map(|TokenWithProject { row, project_slug }| {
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
                project_slug,
            }
        })
        .collect())
}

pub async fn revoke_by_name(
    connection: &mut crate::WriteConnection<'_>,
    name: &crate::types::mcp::McpTokenName,
) -> Result<RevokeMcpTokenOutcome, crate::Error> {
    let now = connection.now();
    let updated: Option<McpTokenRow> = diesel::update(
        crate::schema::mcp_tokens::table
            .filter(crate::schema::mcp_tokens::name.eq(name))
            .filter(crate::schema::mcp_tokens::analysis_id.is_null())
            .filter(crate::schema::mcp_tokens::revoked_at.is_null()),
    )
    .set((
        crate::schema::mcp_tokens::revoked_at.eq(Some(now.get())),
        crate::schema::mcp_tokens::token_sha256
            .eq(Option::<crate::types::mcp::McpTokenDigest>::None),
    ))
    .returning(McpTokenRow::as_returning())
    .get_at_most_one(connection)
    .await?;
    Ok(match updated {
        Some(row) => RevokeMcpTokenOutcome::Revoked(row),
        None => RevokeMcpTokenOutcome::NotFound,
    })
}
