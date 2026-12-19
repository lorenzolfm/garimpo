pub const CHANNEL_NAME_LEN_MAX: usize = 80;
pub const TARGET_PREVIEW_LEN_MAX: usize = 160;
pub const TELEGRAM_CHAT_ID_LEN_MAX: usize = 128;
pub const DELIVERY_ERROR_LEN_MAX: usize = 256;

crate::types::ci::sql_enum! {
    pub NotificationChannelKind as crate::schema::sql_types::NotificationChannelKind,
        "notification_channel_kind"
    {
        Telegram => "telegram",
        Webhook => "webhook",
    }
}

crate::types::ci::sql_enum! {
    pub NotificationDeliveryStatus as crate::schema::sql_types::NotificationDeliveryStatus,
        "notification_delivery_status"
    {
        Succeeded => "succeeded",
        Failed => "failed",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationTextError {
    Empty,
    TooLong { len: usize, max: usize },
    ControlCharacters,
    InvalidTelegramChatId,
}

impl std::fmt::Display for NotificationTextError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("must not be empty"),
            Self::TooLong { len, max } => {
                write!(formatter, "is {len} characters, exceeding maximum {max}")
            },
            Self::ControlCharacters => formatter.write_str("must not contain control characters"),
            Self::InvalidTelegramChatId => {
                formatter.write_str("must be a numeric Telegram chat ID or @username")
            },
        }
    }
}

impl std::error::Error for NotificationTextError {}

fn validate_trimmed_line(raw: &str, max_chars: usize) -> Result<String, NotificationTextError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(NotificationTextError::Empty);
    }
    let len = trimmed.chars().count();
    if len > max_chars {
        return Err(NotificationTextError::TooLong { len, max: max_chars });
    }
    if trimmed.bytes().any(|byte| byte < 0x20 || byte == 0x7f) {
        return Err(NotificationTextError::ControlCharacters);
    }
    Ok(trimmed.to_owned())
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
#[diesel(sql_type = diesel::sql_types::Text)]
pub struct NotificationChannelName(String);

impl NotificationChannelName {
    pub fn parse(raw: &str) -> Result<Self, NotificationTextError> {
        Ok(Self(validate_trimmed_line(raw, CHANNEL_NAME_LEN_MAX)?))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl diesel::serialize::ToSql<diesel::sql_types::Text, diesel::pg::Pg> for NotificationChannelName {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        <str as diesel::serialize::ToSql<diesel::sql_types::Text, diesel::pg::Pg>>::to_sql(
            self.as_str(),
            out,
        )
    }
}

impl diesel::deserialize::FromSql<diesel::sql_types::Text, diesel::pg::Pg>
    for NotificationChannelName
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw = <String as diesel::deserialize::FromSql<
            diesel::sql_types::Text,
            diesel::pg::Pg,
        >>::from_sql(bytes)?;
        Self::parse(&raw).map_err(|error| format!("notification channel name: {error}").into())
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Text)]
pub struct TargetPreview(String);

impl TargetPreview {
    pub fn parse(raw: &str) -> Result<Self, NotificationTextError> {
        Ok(Self(validate_trimmed_line(raw, TARGET_PREVIEW_LEN_MAX)?))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl diesel::serialize::ToSql<diesel::sql_types::Text, diesel::pg::Pg> for TargetPreview {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        <str as diesel::serialize::ToSql<diesel::sql_types::Text, diesel::pg::Pg>>::to_sql(
            self.as_str(),
            out,
        )
    }
}

impl diesel::deserialize::FromSql<diesel::sql_types::Text, diesel::pg::Pg> for TargetPreview {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw = <String as diesel::deserialize::FromSql<
            diesel::sql_types::Text,
            diesel::pg::Pg,
        >>::from_sql(bytes)?;
        Self::parse(&raw).map_err(|error| format!("notification target preview: {error}").into())
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::expression::AsExpression, diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::Text)]
pub struct TelegramChatId(String);

impl TelegramChatId {
    pub fn parse(raw: &str) -> Result<Self, NotificationTextError> {
        let trimmed = validate_trimmed_line(raw, TELEGRAM_CHAT_ID_LEN_MAX)?;
        if let Some(username) = trimmed.strip_prefix('@') {
            let valid_username = (5..=32).contains(&username.len())
                && username.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
            if !valid_username {
                return Err(NotificationTextError::InvalidTelegramChatId);
            }
            return Ok(Self(trimmed));
        }
        let digits = trimmed.strip_prefix('-').unwrap_or(&trimmed);
        let valid_numeric = !digits.is_empty()
            && digits.len() <= 20
            && digits.bytes().all(|byte| byte.is_ascii_digit());
        if !valid_numeric {
            return Err(NotificationTextError::InvalidTelegramChatId);
        }
        Ok(Self(trimmed))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl diesel::serialize::ToSql<diesel::sql_types::Text, diesel::pg::Pg> for TelegramChatId {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        <str as diesel::serialize::ToSql<diesel::sql_types::Text, diesel::pg::Pg>>::to_sql(
            self.as_str(),
            out,
        )
    }
}

impl diesel::deserialize::FromSql<diesel::sql_types::Text, diesel::pg::Pg> for TelegramChatId {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw = <String as diesel::deserialize::FromSql<
            diesel::sql_types::Text,
            diesel::pg::Pg,
        >>::from_sql(bytes)?;
        Self::parse(&raw).map_err(|error| format!("telegram chat id: {error}").into())
    }
}
