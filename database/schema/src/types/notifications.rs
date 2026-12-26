pub const CHANNEL_NAME_LEN_MAX: usize = 80;
pub const TARGET_PREVIEW_LEN_MAX: usize = 160;
pub const TELEGRAM_CHAT_ID_LEN_MAX: usize = 128;
pub const DELIVERY_ERROR_LEN_MAX: usize = 256;
pub const DELIVERY_HTTP_STATUS_MIN: i16 = 100;
pub const DELIVERY_HTTP_STATUS_MAX: i16 = 999;

crate::types::diesel_macros::sql_enum! {
    pub NotificationChannelKind as crate::schema::sql_types::NotificationChannelKind,
        "notification_channel_kind"
    {
        Telegram => "telegram",
        Webhook => "webhook",
    }
}

crate::types::diesel_macros::sql_enum! {
    pub NotificationDeliveryStatus as crate::schema::sql_types::NotificationDeliveryStatus,
        "notification_delivery_status"
    {
        Succeeded => "succeeded",
        Failed => "failed",
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = diesel::sql_types::SmallInt)]
pub struct DeliveryHttpStatus(i16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryHttpStatusError(pub i32);

impl std::fmt::Display for DeliveryHttpStatusError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "HTTP status {} is not in {DELIVERY_HTTP_STATUS_MIN}..={DELIVERY_HTTP_STATUS_MAX}",
            self.0
        )
    }
}

impl std::error::Error for DeliveryHttpStatusError {}

impl DeliveryHttpStatus {
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0.unsigned_abs()
    }

    #[must_use]
    pub const fn is_success(self) -> bool {
        matches!(self.0, 200..=299)
    }

    #[must_use]
    pub const fn is_transient(self) -> bool {
        self.0 == 429 || self.0 >= 500
    }
}

impl TryFrom<i16> for DeliveryHttpStatus {
    type Error = DeliveryHttpStatusError;

    fn try_from(raw: i16) -> Result<Self, Self::Error> {
        if (DELIVERY_HTTP_STATUS_MIN..=DELIVERY_HTTP_STATUS_MAX).contains(&raw) {
            Ok(Self(raw))
        } else {
            Err(DeliveryHttpStatusError(i32::from(raw)))
        }
    }
}

impl TryFrom<u16> for DeliveryHttpStatus {
    type Error = DeliveryHttpStatusError;

    fn try_from(raw: u16) -> Result<Self, Self::Error> {
        i16::try_from(raw)
            .map_err(|_| DeliveryHttpStatusError(i32::from(raw)))
            .and_then(Self::try_from)
    }
}

impl std::fmt::Display for DeliveryHttpStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

impl diesel::serialize::ToSql<diesel::sql_types::SmallInt, diesel::pg::Pg> for DeliveryHttpStatus {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        <i16 as diesel::serialize::ToSql<diesel::sql_types::SmallInt, diesel::pg::Pg>>::to_sql(
            &self.0, out,
        )
    }
}

impl diesel::deserialize::FromSql<diesel::sql_types::SmallInt, diesel::pg::Pg>
    for DeliveryHttpStatus
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let raw = <i16 as diesel::deserialize::FromSql<
            diesel::sql_types::SmallInt,
            diesel::pg::Pg,
        >>::from_sql(bytes)?;
        Self::try_from(raw).map_err(Into::into)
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
