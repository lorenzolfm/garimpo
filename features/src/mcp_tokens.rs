use base64::Engine as _;

pub const TOKEN_PREFIX: &str = "gmcp_";
pub const LIST_LIMIT_DEFAULT: u16 = 100;

#[derive(Debug)]
pub enum Error {
    Database(database::Error),
    Random(getrandom::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => std::fmt::Display::fmt(error, formatter),
            Self::Random(error) => write!(formatter, "failed to generate random token: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<database::Error> for Error {
    fn from(error: database::Error) -> Self {
        Self::Database(error)
    }
}

fn generate_token()
-> Result<(zeroize::Zeroizing<String>, database::types::mcp::McpTokenDigest), Error> {
    let mut raw = zeroize::Zeroizing::new([0_u8; database::types::mcp::MCP_TOKEN_BYTES]);
    getrandom::fill(&mut *raw).map_err(Error::Random)?;
    let encoded_body = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(*raw);
    let mut full =
        zeroize::Zeroizing::new(String::with_capacity(TOKEN_PREFIX.len() + encoded_body.len()));
    full.push_str(TOKEN_PREFIX);
    full.push_str(&encoded_body);
    let digest = database::types::mcp::McpTokenDigest::from_token_bytes(full.as_bytes());
    Ok((full, digest))
}

pub struct PreparedMcpToken {
    name: database::types::mcp::McpTokenName,
    scope: database::types::mcp::McpTokenScope,
    ttl: database::types::mcp::McpTokenTtl,
    token: zeroize::Zeroizing<String>,
    digest: database::types::mcp::McpTokenDigest,
}

impl std::fmt::Debug for PreparedMcpToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedMcpToken")
            .field("name", &self.name)
            .field("scope", &self.scope)
            .field("ttl", &self.ttl)
            .finish_non_exhaustive()
    }
}

impl PreparedMcpToken {
    #[must_use]
    pub fn token(&self) -> &str {
        self.token.as_str()
    }
}

#[must_use]
#[derive(Debug)]
pub enum PrepareOutcome {
    Prepared(PreparedMcpToken),
    NameTaken,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateOutcome {
    Created(database::queries::mcp_tokens::McpTokenRow),
    NameTaken,
}

#[must_use]
pub enum MintOutcome {
    Minted { row: database::queries::mcp_tokens::McpTokenRow, token: zeroize::Zeroizing<String> },
    NameTaken,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthenticateOutcome {
    Authenticated(database::queries::mcp_tokens::McpTokenRow),
    Unauthenticated,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevokeOutcome {
    Revoked(database::queries::mcp_tokens::McpTokenRow),
    NotFound,
}

pub async fn prepare(
    pool: &database::Pool,
    name: database::types::mcp::McpTokenName,
    scope: database::types::mcp::McpTokenScope,
    ttl: database::types::mcp::McpTokenTtl,
) -> Result<PrepareOutcome, Error> {
    let check_name = name.clone();
    let name_exists = pool
        .read(async move |connection| {
            database::queries::mcp_tokens::active_name_exists(connection, &check_name).await
        })
        .await?;
    if name_exists {
        return Ok(PrepareOutcome::NameTaken);
    }
    let (token, digest) = generate_token()?;
    Ok(PrepareOutcome::Prepared(PreparedMcpToken { name, scope, ttl, token, digest }))
}

pub async fn create(
    pool: &database::Pool,
    prepared: PreparedMcpToken,
) -> Result<CreateOutcome, database::Error> {
    let PreparedMcpToken { name, scope, ttl, token, digest } = prepared;
    drop(token);
    let created = pool
        .write(async move |connection| {
            database::queries::mcp_tokens::create(connection, &name, scope, &digest, ttl).await
        })
        .await?;
    Ok(match created {
        database::queries::mcp_tokens::CreateMcpTokenOutcome::Created(row) => {
            CreateOutcome::Created(row)
        },
        database::queries::mcp_tokens::CreateMcpTokenOutcome::NameTaken => CreateOutcome::NameTaken,
    })
}

pub async fn mint(
    pool: &database::Pool,
    name: database::types::mcp::McpTokenName,
    scope: database::types::mcp::McpTokenScope,
    ttl: database::types::mcp::McpTokenTtl,
) -> Result<MintOutcome, Error> {
    let (token, digest) = generate_token()?;
    let created = pool
        .write(async move |connection| {
            database::queries::mcp_tokens::create(connection, &name, scope, &digest, ttl).await
        })
        .await?;
    Ok(match created {
        database::queries::mcp_tokens::CreateMcpTokenOutcome::Created(row) => {
            MintOutcome::Minted { row, token }
        },
        database::queries::mcp_tokens::CreateMcpTokenOutcome::NameTaken => MintOutcome::NameTaken,
    })
}

pub async fn authenticate(
    pool: &database::Pool,
    bearer_token: &str,
) -> Result<AuthenticateOutcome, database::Error> {
    if bearer_token.is_empty()
        || bearer_token.len() > database::types::mcp::MCP_TOKEN_TEXT_BYTES_MAX
    {
        return Ok(AuthenticateOutcome::Unauthenticated);
    }
    let digest = database::types::mcp::McpTokenDigest::from_token_bytes(bearer_token.as_bytes());
    let found = pool
        .read(async move |connection| {
            database::queries::mcp_tokens::find_active_by_digest(connection, &digest).await
        })
        .await?;
    Ok(match found {
        Some(row) => AuthenticateOutcome::Authenticated(row),
        None => AuthenticateOutcome::Unauthenticated,
    })
}

pub async fn list(
    pool: &database::Pool,
    limit: std::num::NonZeroU16,
) -> Result<Vec<database::queries::mcp_tokens::McpTokenRow>, database::Error> {
    pool.read(async move |connection| database::queries::mcp_tokens::list(connection, limit).await)
        .await
}

pub async fn revoke_by_name(
    pool: &database::Pool,
    name: database::types::mcp::McpTokenName,
) -> Result<RevokeOutcome, database::Error> {
    let outcome = pool
        .write(async move |connection| {
            database::queries::mcp_tokens::revoke_by_name(connection, &name).await
        })
        .await?;
    Ok(match outcome {
        database::queries::mcp_tokens::RevokeMcpTokenOutcome::Revoked(row) => {
            RevokeOutcome::Revoked(row)
        },
        database::queries::mcp_tokens::RevokeMcpTokenOutcome::NotFound => RevokeOutcome::NotFound,
    })
}
