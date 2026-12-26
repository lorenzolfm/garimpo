use sha2::Digest as _;
use std::io::Write as _;

pub const MCP_TOKEN_NAME_SIZE_MAX: usize = 64;
pub const MCP_TOKEN_TEXT_BYTES_MAX: usize = 256;
pub const MCP_TOKEN_BYTES: usize = 32;
pub const SIGNAL_QUERY_BYTES_MAX: usize = 4_096;
pub const MCP_TOKEN_DIGEST_BYTES: usize = 32;
pub const MCP_TOKEN_TTL_MIN: std::time::Duration = std::time::Duration::from_secs(1);
pub const MCP_TOKEN_TTL_MAX: std::time::Duration = std::time::Duration::from_hours(30 * 24);
pub const ANALYST_TOKEN_TTL_MAX: std::time::Duration = std::time::Duration::from_hours(24);

const _: () = assert!(size_of::<sha2::digest::Output<sha2::Sha256>>() == MCP_TOKEN_DIGEST_BYTES);
const _: () = assert!(MCP_TOKEN_TTL_MIN.as_secs() < MCP_TOKEN_TTL_MAX.as_secs());
const _: () = assert!(ANALYST_TOKEN_TTL_MAX.as_secs() < MCP_TOKEN_TTL_MAX.as_secs());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpTokenValueError(&'static str);

impl McpTokenValueError {
    #[must_use]
    pub const fn new(message: &'static str) -> Self {
        Self(message)
    }
}

impl std::fmt::Display for McpTokenValueError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for McpTokenValueError {}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::McpTokenScope)]
pub enum McpTokenScope {
    Read,
    Write,
    Analyst,
}

impl McpTokenScope {
    pub const ALL: &[Self] = &[Self::Read, Self::Write, Self::Analyst];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Analyst => "analyst",
        }
    }

    #[must_use]
    pub const fn writes(self) -> bool {
        match self {
            Self::Write => true,
            Self::Read | Self::Analyst => false,
        }
    }
}

impl std::fmt::Display for McpTokenScope {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for McpTokenScope {
    type Err = McpTokenValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "read" => Ok(Self::Read),
            "write" => Ok(Self::Write),
            "analyst" => Ok(Self::Analyst),
            _ => Err(McpTokenValueError("scope must be 'read', 'write' or 'analyst'")),
        }
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::McpTokenScope, diesel::pg::Pg>
    for McpTokenScope
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        out.write_all(self.as_str().as_bytes())?;
        Ok(diesel::serialize::IsNull::No)
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::McpTokenScope, diesel::pg::Pg>
    for McpTokenScope
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text = std::str::from_utf8(bytes.as_bytes())?;
        text.parse::<Self>().map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::McpScheduleTool)]
pub enum McpScheduleTool {
    CreateSchedule,
    BookSlot,
    CancelSlot,
}

impl McpScheduleTool {
    pub const ALL: &[Self] = &[Self::CreateSchedule, Self::BookSlot, Self::CancelSlot];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CreateSchedule => "create_schedule",
            Self::BookSlot => "book_slot",
            Self::CancelSlot => "cancel_slot",
        }
    }
}

impl std::fmt::Display for McpScheduleTool {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for McpScheduleTool {
    type Err = McpTokenValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "create_schedule" => Ok(Self::CreateSchedule),
            "book_slot" => Ok(Self::BookSlot),
            "cancel_slot" => Ok(Self::CancelSlot),
            _ => Err(McpTokenValueError(
                "schedule tool must be 'create_schedule', 'book_slot', or 'cancel_slot'",
            )),
        }
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::McpScheduleTool, diesel::pg::Pg>
    for McpScheduleTool
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        out.write_all(self.as_str().as_bytes())?;
        Ok(diesel::serialize::IsNull::No)
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::McpScheduleTool, diesel::pg::Pg>
    for McpScheduleTool
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text = std::str::from_utf8(bytes.as_bytes())?;
        text.parse::<Self>().map_err(Into::into)
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::McpObservabilityTool)]
pub enum McpObservabilityTool {
    SetProjectObservability,
    UpsertProjectProbe,
    DeleteProjectProbe,
}

impl McpObservabilityTool {
    pub const ALL: &[Self] =
        &[Self::SetProjectObservability, Self::UpsertProjectProbe, Self::DeleteProjectProbe];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SetProjectObservability => "set_project_observability",
            Self::UpsertProjectProbe => "upsert_project_probe",
            Self::DeleteProjectProbe => "delete_project_probe",
        }
    }
}

impl std::fmt::Display for McpObservabilityTool {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for McpObservabilityTool {
    type Err = McpTokenValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "set_project_observability" => Ok(Self::SetProjectObservability),
            "upsert_project_probe" => Ok(Self::UpsertProjectProbe),
            "delete_project_probe" => Ok(Self::DeleteProjectProbe),
            _ => Err(McpTokenValueError(
                "observability tool must be 'set_project_observability', \
                 'upsert_project_probe', or 'delete_project_probe'",
            )),
        }
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::McpObservabilityTool, diesel::pg::Pg>
    for McpObservabilityTool
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        out.write_all(self.as_str().as_bytes())?;
        Ok(diesel::serialize::IsNull::No)
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::McpObservabilityTool, diesel::pg::Pg>
    for McpObservabilityTool
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text = std::str::from_utf8(bytes.as_bytes())?;
        text.parse::<Self>().map_err(Into::into)
    }
}

const fn is_mcp_token_name(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > MCP_TOKEN_NAME_SIZE_MAX {
        return false;
    }
    let mut word_starts = true;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'a'..=b'z' | b'0'..=b'9' => word_starts = false,
            b'.' | b'_' | b'-' if !word_starts => word_starts = true,
            _ => return false,
        }
        index += 1;
    }
    !word_starts
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::McpTokenName)]
pub struct McpTokenName(String);

const INVALID_MCP_TOKEN_NAME: McpTokenValueError = McpTokenValueError(
    "name must be lowercase alphanumeric words joined by '.', '_' or '-', at most 64 bytes",
);

impl McpTokenName {
    pub fn parse<'text>(
        text: impl Into<std::borrow::Cow<'text, str>>,
    ) -> Result<Self, McpTokenValueError> {
        let text = text.into();
        if !is_mcp_token_name(&text) {
            return Err(INVALID_MCP_TOKEN_NAME);
        }
        Ok(Self(text.into_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl std::ops::Deref for McpTokenName {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::fmt::Display for McpTokenName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::str::FromStr for McpTokenName {
    type Err = McpTokenValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl TryFrom<String> for McpTokenName {
    type Error = McpTokenValueError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(text)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::McpTokenName, diesel::pg::Pg>
    for McpTokenName
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::McpTokenName, diesel::pg::Pg>
    for McpTokenName
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::parse(text).map_err(|error| format!("an mcp_token_name that {error}").into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpTokenTtl(std::time::Duration);

impl McpTokenTtl {
    pub const DEFAULT: Self = Self(MCP_TOKEN_TTL_MAX);

    pub fn try_new(duration: std::time::Duration) -> Result<Self, McpTokenValueError> {
        if duration < MCP_TOKEN_TTL_MIN || duration > MCP_TOKEN_TTL_MAX {
            return Err(McpTokenValueError("ttl must be in 1s..=30d"));
        }
        if duration.subsec_nanos() % 1_000 != 0 {
            return Err(McpTokenValueError("ttl must have microsecond precision"));
        }
        Ok(Self(duration))
    }

    #[must_use]
    pub const fn get(self) -> std::time::Duration {
        self.0
    }
}

impl std::str::FromStr for McpTokenTtl {
    type Err = McpTokenValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let Some((digits, unit)) = text.split_at_checked(text.len().saturating_sub(1)) else {
            return Err(McpTokenValueError(
                "ttl must be a positive integer followed by s, m, h or d",
            ));
        };
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(McpTokenValueError(
                "ttl must be a positive integer followed by s, m, h or d",
            ));
        }
        let amount =
            digits.parse::<u64>().map_err(|_| McpTokenValueError("ttl must be in 1s..=30d"))?;
        let multiplier: u64 = match unit {
            "s" => 1,
            "m" => 60,
            "h" => 3_600,
            "d" => 86_400,
            _ => {
                return Err(McpTokenValueError(
                    "ttl must be a positive integer followed by s, m, h or d",
                ));
            },
        };
        let seconds =
            amount.checked_mul(multiplier).ok_or(McpTokenValueError("ttl must be in 1s..=30d"))?;
        Self::try_new(std::time::Duration::from_secs(seconds))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalystTokenTtl(McpTokenTtl);

impl AnalystTokenTtl {
    #[must_use]
    pub const fn get(self) -> McpTokenTtl {
        self.0
    }
}

impl TryFrom<McpTokenTtl> for AnalystTokenTtl {
    type Error = McpTokenValueError;

    fn try_from(ttl: McpTokenTtl) -> Result<Self, Self::Error> {
        if ttl.get() > ANALYST_TOKEN_TTL_MAX {
            return Err(McpTokenValueError("an analyst token's ttl must be in 1s..=24h"));
        }
        Ok(Self(ttl))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpTokenGrant<Project> {
    Read { ttl: McpTokenTtl },
    Write { ttl: McpTokenTtl },
    Analyst { project: Project, ttl: AnalystTokenTtl },
}

impl<Project> McpTokenGrant<Project> {
    #[must_use]
    pub const fn scope(&self) -> McpTokenScope {
        match self {
            Self::Read { .. } => McpTokenScope::Read,
            Self::Write { .. } => McpTokenScope::Write,
            Self::Analyst { .. } => McpTokenScope::Analyst,
        }
    }

    #[must_use]
    pub const fn ttl(&self) -> McpTokenTtl {
        match self {
            Self::Read { ttl } | Self::Write { ttl } => *ttl,
            Self::Analyst { ttl, .. } => ttl.get(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpTokenReach {
    EveryProject,
    OneProject(crate::types::ProjectId),
}

impl McpTokenReach {
    #[must_use]
    pub fn holds(self, project: crate::types::ProjectId) -> bool {
        match self {
            Self::EveryProject => true,
            Self::OneProject(own) => own == project,
        }
    }
}

crate::types::diesel_macros::validated_text_domain!(
    SignalQueryText as "signal_query_text" over SignalQueryText,
    check: check_signal_query_text
);

fn check_signal_query_text(value: &str) -> Result<(), &'static str> {
    if value.len() > SIGNAL_QUERY_BYTES_MAX {
        return Err("must be at most 4096 bytes");
    }
    if value.contains('\0') {
        return Err("must not contain NUL bytes");
    }
    Ok(())
}

#[derive(Clone, PartialEq, Eq, diesel::expression::AsExpression)]
#[diesel(sql_type = crate::schema::sql_types::Sha256)]
pub struct McpTokenDigest([u8; MCP_TOKEN_DIGEST_BYTES]);

impl std::fmt::Debug for McpTokenDigest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("McpTokenDigest(..)")
    }
}

impl McpTokenDigest {
    #[must_use]
    pub fn from_token_bytes(token: &[u8]) -> Self {
        Self(sha2::Sha256::digest(token).into())
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::Sha256, diesel::pg::Pg> for McpTokenDigest {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Binary, diesel::pg::Pg>::to_sql(
            self.0.as_slice(),
            &mut out.reborrow(),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_mcp_token_names_scopes_and_ttls_within_bounds() {
        for good in ["claude", "claude-desktop", "lune_agent.1", "a"] {
            let parsed = good.parse::<crate::types::mcp::McpTokenName>().unwrap();
            assert_eq!(parsed.as_str(), good);
        }
        for bad in ["", "Claude", "-leading", "trailing-", "a--b", "has space", &"a".repeat(65)] {
            let from_str_err = bad.parse::<crate::types::mcp::McpTokenName>().unwrap_err();
            let parse_err = crate::types::mcp::McpTokenName::parse(bad).unwrap_err();
            assert_eq!(from_str_err, crate::types::mcp::INVALID_MCP_TOKEN_NAME, "{bad:?}");
            assert_eq!(parse_err, crate::types::mcp::INVALID_MCP_TOKEN_NAME, "{bad:?}");
        }

        for scope in crate::types::mcp::McpTokenScope::ALL {
            assert_eq!(scope.as_str().parse::<crate::types::mcp::McpTokenScope>(), Ok(*scope));
        }
        for bad in ["", "admin", "READ"] {
            assert!(bad.parse::<crate::types::mcp::McpTokenScope>().is_err(), "{bad:?}");
        }

        for tool in crate::types::mcp::McpScheduleTool::ALL {
            assert_eq!(tool.as_str().parse::<crate::types::mcp::McpScheduleTool>(), Ok(*tool));
        }
        for bad in ["", "trigger_run", "BookSlot"] {
            assert!(bad.parse::<crate::types::mcp::McpScheduleTool>().is_err(), "{bad:?}");
        }

        assert_eq!(
            "1s".parse::<crate::types::mcp::McpTokenTtl>().unwrap().get(),
            std::time::Duration::from_secs(1)
        );
        assert_eq!(
            "30d".parse::<crate::types::mcp::McpTokenTtl>().unwrap().get(),
            crate::types::mcp::MCP_TOKEN_TTL_MAX
        );
        assert_eq!(
            "24h".parse::<crate::types::mcp::McpTokenTtl>().unwrap().get(),
            std::time::Duration::from_hours(24)
        );
        assert_eq!(
            "15m".parse::<crate::types::mcp::McpTokenTtl>().unwrap().get(),
            std::time::Duration::from_mins(15)
        );
        for bad in ["", "0s", "0d", "31d", "721h", "30", "1w", "-1d", "999999999999999999999d"] {
            assert!(bad.parse::<crate::types::mcp::McpTokenTtl>().is_err(), "{bad:?}");
        }

        for (text, short) in [("1s", true), ("24h", true), ("25h", false), ("30d", false)] {
            let ttl: crate::types::mcp::McpTokenTtl = text.parse().unwrap();
            let analyst = crate::types::mcp::AnalystTokenTtl::try_from(ttl);
            assert_eq!(analyst.is_ok(), short, "{text}");
        }

        let digest = crate::types::mcp::McpTokenDigest::from_token_bytes(b"gmcp_secret");
        assert_eq!(format!("{digest:?}"), "McpTokenDigest(..)");
    }
}
