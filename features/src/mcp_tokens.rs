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

pub(crate) const ENCODED_TOKEN_BODY_BYTES: usize = 43;
const TOKEN_PREFIX_BYTES_MAX: usize =
    database::types::mcp::MCP_TOKEN_TEXT_BYTES_MAX - ENCODED_TOKEN_BODY_BYTES;

const _: () = assert!(database::types::mcp::MCP_TOKEN_BYTES > 0);
const _: () = assert!(database::types::mcp::MCP_TOKEN_BYTES == database::types::ci::CI_TOKEN_BYTES);
const _: () =
    assert!(ENCODED_TOKEN_BODY_BYTES == (database::types::mcp::MCP_TOKEN_BYTES * 4).div_ceil(3));
const _: () = assert!(
    database::types::mcp::MCP_TOKEN_TEXT_BYTES_MAX == database::types::ci::CI_TOKEN_TEXT_BYTES_MAX
);
const _: () = assert!(
    TOKEN_PREFIX.len() + ENCODED_TOKEN_BODY_BYTES <= database::types::mcp::MCP_TOKEN_TEXT_BYTES_MAX
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TokenPrefix(&'static str);

impl TokenPrefix {
    #[must_use]
    pub(crate) const fn try_new(raw: &'static str) -> Option<Self> {
        let bytes = raw.as_bytes();
        if bytes.is_empty() || bytes.len() > TOKEN_PREFIX_BYTES_MAX {
            return None;
        }
        let mut index = 0;
        while index < bytes.len() {
            if !bytes[index].is_ascii_graphic() {
                return None;
            }
            index += 1;
        }
        Some(Self(raw))
    }

    #[must_use]
    pub(crate) const fn new(raw: &'static str) -> Self {
        let made = Self::try_new(raw);
        assert!(
            made.is_some(),
            "token prefix must be 1..=TOKEN_PREFIX_BYTES_MAX ASCII graphic bytes"
        );
        match made {
            Some(prefix) => prefix,
            None => unreachable!(),
        }
    }

    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        self.0
    }
}

const MCP_TOKEN_PREFIX: TokenPrefix = TokenPrefix::new(TOKEN_PREFIX);

pub(crate) fn generate_random_token(
    prefix: Option<TokenPrefix>,
) -> Result<zeroize::Zeroizing<String>, Error> {
    let mut raw = zeroize::Zeroizing::new([0_u8; database::types::mcp::MCP_TOKEN_BYTES]);
    getrandom::fill(&mut *raw).map_err(Error::Random)?;
    let prefix_str = prefix.map_or("", TokenPrefix::as_str);
    let capacity = prefix_str.len() + ENCODED_TOKEN_BODY_BYTES;
    assert!(capacity <= database::types::mcp::MCP_TOKEN_TEXT_BYTES_MAX);
    let mut full = zeroize::Zeroizing::new(String::with_capacity(capacity));
    full.push_str(prefix_str);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode_string(raw.as_slice(), &mut full);
    if let Some(prefix) = prefix {
        assert!(full.starts_with(prefix.as_str()));
    }
    assert_eq!(full.len(), capacity);
    assert_eq!(full.capacity(), capacity);
    Ok(full)
}

pub(crate) fn generate_token()
-> Result<(zeroize::Zeroizing<String>, database::types::mcp::McpTokenDigest), Error> {
    let full = generate_random_token(Some(MCP_TOKEN_PREFIX))?;
    assert!(full.starts_with(TOKEN_PREFIX));
    assert_eq!(full.len(), TOKEN_PREFIX.len() + ENCODED_TOKEN_BODY_BYTES);
    assert!(full.len() <= database::types::mcp::MCP_TOKEN_TEXT_BYTES_MAX);
    let digest = database::types::mcp::McpTokenDigest::from_token_bytes(full.as_bytes());
    Ok((full, digest))
}

pub struct PreparedMcpToken {
    name: database::types::mcp::McpTokenName,
    grant: database::types::mcp::McpTokenGrant<database::types::ProjectId>,
    token: zeroize::Zeroizing<String>,
    digest: database::types::mcp::McpTokenDigest,
}

impl std::fmt::Debug for PreparedMcpToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedMcpToken")
            .field("name", &self.name)
            .field("grant", &self.grant)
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
    ProjectNotFound(database::types::ProjectSlug),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateOutcome {
    Created(database::queries::mcp_tokens::McpTokenRow),
    NameTaken,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthenticateOutcome {
    Authenticated(database::queries::mcp_tokens::AuthenticatedMcpToken),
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
    grant: database::types::mcp::McpTokenGrant<database::types::ProjectSlug>,
) -> Result<PrepareOutcome, Error> {
    let check_name = name.clone();
    let checked = pool
        .read(async move |connection| {
            if database::queries::mcp_tokens::active_name_exists(connection, &check_name).await? {
                return Ok(Err(PrepareOutcome::NameTaken));
            }
            Ok(Ok(match &grant {
                database::types::mcp::McpTokenGrant::Read { ttl } => {
                    database::types::mcp::McpTokenGrant::Read { ttl: *ttl }
                },
                database::types::mcp::McpTokenGrant::Write { ttl } => {
                    database::types::mcp::McpTokenGrant::Write { ttl: *ttl }
                },
                database::types::mcp::McpTokenGrant::Analyst { project, ttl } => {
                    let found =
                        database::queries::projects::get_by_slug(connection, project).await?;
                    let Some(found) = found else {
                        return Ok(Err(PrepareOutcome::ProjectNotFound(project.clone())));
                    };
                    database::types::mcp::McpTokenGrant::Analyst { project: found.id, ttl: *ttl }
                },
            }))
        })
        .await?;
    let grant = match checked {
        Ok(grant) => grant,
        Err(refused) => return Ok(refused),
    };
    let (token, digest) = generate_token()?;
    Ok(PrepareOutcome::Prepared(PreparedMcpToken { name, grant, token, digest }))
}

pub async fn create(
    pool: &database::Pool,
    prepared: PreparedMcpToken,
) -> Result<CreateOutcome, database::Error> {
    let PreparedMcpToken { name, grant, token, digest } = prepared;
    drop(token);
    let created = pool
        .write(async move |connection| {
            database::queries::mcp_tokens::create(connection, &name, grant, &digest).await
        })
        .await?;
    Ok(match created {
        database::queries::mcp_tokens::CreateMcpTokenOutcome::Created(row) => {
            CreateOutcome::Created(row)
        },
        database::queries::mcp_tokens::CreateMcpTokenOutcome::NameTaken => CreateOutcome::NameTaken,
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
) -> Result<Vec<database::queries::mcp_tokens::McpTokenListing>, database::Error> {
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

#[cfg(test)]
mod tests {
    #[test]
    fn token_prefix_rejects_invalid_and_accepts_valid() {
        const MAX_VALID: [u8; super::TOKEN_PREFIX_BYTES_MAX] =
            [b'a'; super::TOKEN_PREFIX_BYTES_MAX];
        const TOO_LONG: [u8; super::TOKEN_PREFIX_BYTES_MAX + 1] =
            [b'a'; super::TOKEN_PREFIX_BYTES_MAX + 1];
        assert_eq!(super::TokenPrefix::try_new(""), None);
        assert_eq!(super::TokenPrefix::try_new("has space"), None);
        assert_eq!(super::TokenPrefix::try_new("line\n"), None);
        assert_eq!(super::TokenPrefix::try_new("non_ascii_\u{00e9}"), None);
        assert_eq!(super::TokenPrefix::try_new(super::TOKEN_PREFIX), Some(super::MCP_TOKEN_PREFIX));
        let max_valid = std::str::from_utf8(&MAX_VALID).unwrap();
        let too_long = std::str::from_utf8(&TOO_LONG).unwrap();
        assert_eq!(
            super::TokenPrefix::try_new(max_valid).map(super::TokenPrefix::as_str),
            Some(max_valid)
        );
        assert_eq!(super::TokenPrefix::try_new(too_long), None);
    }

    #[test]
    fn generate_random_token_without_prefix() {
        let first = super::generate_random_token(None).unwrap();
        let second = super::generate_random_token(None).unwrap();
        assert_eq!(first.len(), super::ENCODED_TOKEN_BODY_BYTES);
        assert_eq!(second.len(), super::ENCODED_TOKEN_BODY_BYTES);
        assert_ne!(first.as_str(), second.as_str());
    }

    #[test]
    fn generate_random_token_preserves_prefix() {
        let first = super::generate_random_token(Some(super::MCP_TOKEN_PREFIX)).unwrap();
        let second = super::generate_random_token(Some(super::MCP_TOKEN_PREFIX)).unwrap();
        assert!(first.starts_with(super::TOKEN_PREFIX));
        assert!(second.starts_with(super::TOKEN_PREFIX));
        assert_eq!(first.len(), super::TOKEN_PREFIX.len() + super::ENCODED_TOKEN_BODY_BYTES);
        assert_eq!(second.len(), super::TOKEN_PREFIX.len() + super::ENCODED_TOKEN_BODY_BYTES);
        assert_ne!(first.as_str(), second.as_str());
    }

    #[test]
    fn error_display_formats_random_variant() {
        let inner = getrandom::Error::UNEXPECTED;
        let error = super::Error::Random(inner);
        assert_eq!(error.to_string(), format!("failed to generate random token: {inner}"));
    }
}
