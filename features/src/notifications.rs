use seal::Open as _;
use seal::Seal as _;

pub const CHANNELS_PER_PROJECT_MAX: u16 =
    database::queries::notifications::CHANNELS_PER_PROJECT_MAX;
pub const WEBHOOK_URL_BYTES_MAX: usize = 2_048;
pub const TELEGRAM_BOT_TOKEN_BYTES_MAX: usize = 256;
pub const SIGNING_SECRET_BYTES_MAX: usize = 4_096;

const _: () = assert!(CHANNELS_PER_PROJECT_MAX == 20);
const _: () = assert!(WEBHOOK_URL_BYTES_MAX > 0);
const _: () = assert!(TELEGRAM_BOT_TOKEN_BYTES_MAX > 0);
const _: () = assert!(SIGNING_SECRET_BYTES_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationEvent {
    RunFailed,
    RunRecovered,
    FuzzCrash,
}

impl NotificationEvent {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RunFailed => "run_failed",
            Self::RunRecovered => "run_recovered",
            Self::FuzzCrash => "fuzz_crash",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeliverNotification {
    pub channel_id: i64,
    pub run_id: i64,
    pub event: NotificationEvent,
}

impl crate::outbox::Message for DeliverNotification {
    const ADDRESS: crate::outbox::Address = crate::outbox::Address::new("deliver-notification");
    const KIND: crate::outbox::Kind = crate::outbox::Kind::Lasting;
    const CONCURRENCY: crate::outbox::Concurrency = crate::outbox::Concurrency::concurrent(2);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationValidationError {
    EmptyTarget,
    TargetTooLong { max: usize },
    InvalidScheme,
    InvalidUrl(&'static str),
    ForbiddenAddress(&'static str),
    InvalidTelegramBotToken,
    EmptySigningSecret,
    SigningSecretTooLong { max: usize },
    NoEventsSelected,
    InvalidKindFields(&'static str),
}

impl std::fmt::Display for NotificationValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyTarget => formatter.write_str("target must not be empty"),
            Self::TargetTooLong { max } => {
                write!(formatter, "target exceeds maximum length of {max} bytes")
            },
            Self::InvalidScheme => formatter.write_str("webhook URL must start with https://"),
            Self::InvalidUrl(reason) => write!(formatter, "invalid webhook URL: {reason}"),
            Self::ForbiddenAddress(reason) => {
                write!(formatter, "target address is not allowed: {reason}")
            },
            Self::InvalidTelegramBotToken => {
                formatter.write_str("Telegram bot token must match <digits>:<token>")
            },
            Self::EmptySigningSecret => formatter.write_str("signing secret must not be empty"),
            Self::SigningSecretTooLong { max } => {
                write!(formatter, "signing secret exceeds maximum length of {max} bytes")
            },
            Self::NoEventsSelected => {
                formatter.write_str("at least one notification event must be enabled")
            },
            Self::InvalidKindFields(reason) => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for NotificationValidationError {}

#[must_use]
pub fn is_forbidden_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_forbidden_ipv4(v4),
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_ipv4(mapped);
            }
            let segments = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (segments[0] & 0xfe00) == 0xfc00
                || (segments[0] & 0xffc0) == 0xfe80
                || (segments[0] & 0xffc0) == 0xfec0
                || (segments[0] == 0x2001 && segments[1] == 0x0db8)
                || (segments[0] == 0x0064 && segments[1] == 0xff9b)
                || (segments[0] == 0x0100
                    && segments[1] == 0
                    && segments[2] == 0
                    && segments[3] == 0)
        },
    }
}

#[must_use]
const fn is_forbidden_ipv4(v4: std::net::Ipv4Addr) -> bool {
    let [a, b, c, _d] = v4.octets();
    a == 0
        || a == 10
        || a == 127
        || (a == 100 && (b & 0xc0) == 64)
        || (a == 169 && b == 254)
        || (a == 172 && (b & 0xf0) == 16)
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 192 && b == 168)
        || (a == 198 && (b & 0xfe) == 18)
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedWebhookUrl {
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
    pub host_header: String,
    pub preview: database::types::notifications::TargetPreview,
}

pub fn parse_webhook_url(raw: &str) -> Result<ParsedWebhookUrl, NotificationValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(NotificationValidationError::EmptyTarget);
    }
    if trimmed.len() > WEBHOOK_URL_BYTES_MAX {
        return Err(NotificationValidationError::TargetTooLong { max: WEBHOOK_URL_BYTES_MAX });
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(NotificationValidationError::InvalidScheme);
    };
    if !rest.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(NotificationValidationError::InvalidUrl("must contain printable ASCII only"));
    }
    if rest.contains('#') {
        return Err(NotificationValidationError::InvalidUrl("must not contain a fragment"));
    }
    if rest.contains('\\') {
        return Err(NotificationValidationError::InvalidUrl("must not contain backslashes"));
    }
    let (authority, path_and_query) = match rest.find(['/', '?']) {
        Some(index) => {
            let (auth, tail) = rest.split_at(index);
            let pq = if tail.starts_with('/') { tail.to_owned() } else { format!("/{tail}") };
            (auth, pq)
        },
        None => (rest, "/".to_owned()),
    };
    if authority.is_empty() {
        return Err(NotificationValidationError::InvalidUrl("missing host"));
    }
    if authority.contains('@') {
        return Err(NotificationValidationError::InvalidUrl("must not contain userinfo"));
    }
    let (host, port) = parse_host_and_port(authority)?;
    let bare_host = host.trim_start_matches('[').trim_end_matches(']');
    if bare_host.eq_ignore_ascii_case("localhost")
        || bare_host.ends_with(".localhost")
        || bare_host.rsplit('.').next().is_some_and(|label| label.eq_ignore_ascii_case("local"))
        || bare_host.ends_with(".internal")
    {
        return Err(NotificationValidationError::ForbiddenAddress(
            "local or internal hostnames are not allowed",
        ));
    }
    if let Ok(ip) = bare_host.parse::<std::net::IpAddr>()
        && is_forbidden_ip(ip)
    {
        return Err(NotificationValidationError::ForbiddenAddress(
            "loopback, private, link-local, or reserved IP addresses are not allowed",
        ));
    }
    let host_header = if port == 443 { host.clone() } else { format!("{host}:{port}") };
    let preview_raw = format!("https://{host_header}/••••");
    let preview = database::types::notifications::TargetPreview::parse(&preview_raw)
        .map_err(|_| NotificationValidationError::InvalidUrl("host is too long"))?;
    Ok(ParsedWebhookUrl { host: bare_host.to_owned(), port, path_and_query, host_header, preview })
}

fn parse_host_and_port(authority: &str) -> Result<(String, u16), NotificationValidationError> {
    if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, rest)) = bracketed.split_once(']') else {
            return Err(NotificationValidationError::InvalidUrl("unclosed IPv6 bracket"));
        };
        if host.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(NotificationValidationError::InvalidUrl("invalid IPv6 address"));
        }
        let port = match rest {
            "" => 443,
            with_colon => {
                let Some(port_text) = with_colon.strip_prefix(':') else {
                    return Err(NotificationValidationError::InvalidUrl(
                        "invalid suffix after IPv6 host",
                    ));
                };
                parse_nonzero_port(port_text)?
            },
        };
        return Ok((format!("[{host}]"), port));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port_text)) => {
            if host.is_empty() || host.contains(':') {
                return Err(NotificationValidationError::InvalidUrl("invalid host"));
            }
            (host, parse_nonzero_port(port_text)?)
        },
        None => (authority, 443),
    };
    if host.is_empty()
        || host.len() > 253
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
    {
        return Err(NotificationValidationError::InvalidUrl("invalid hostname"));
    }
    Ok((host.to_ascii_lowercase(), port))
}

fn parse_nonzero_port(raw: &str) -> Result<u16, NotificationValidationError> {
    let port: u16 =
        raw.parse().map_err(|_| NotificationValidationError::InvalidUrl("invalid port"))?;
    if port == 0 {
        return Err(NotificationValidationError::InvalidUrl("port must be non-zero"));
    }
    Ok(port)
}

pub fn validate_telegram_bot_token(raw: &str) -> Result<String, NotificationValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(NotificationValidationError::EmptyTarget);
    }
    if trimmed.len() > TELEGRAM_BOT_TOKEN_BYTES_MAX {
        return Err(NotificationValidationError::TargetTooLong {
            max: TELEGRAM_BOT_TOKEN_BYTES_MAX,
        });
    }
    let Some((bot_id, secret)) = trimmed.split_once(':') else {
        return Err(NotificationValidationError::InvalidTelegramBotToken);
    };
    let valid_id = !bot_id.is_empty()
        && bot_id.len() <= 20
        && bot_id.bytes().all(|byte| byte.is_ascii_digit());
    let valid_secret = secret.len() >= 16
        && secret.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if !valid_id || !valid_secret {
        return Err(NotificationValidationError::InvalidTelegramBotToken);
    }
    Ok(trimmed.to_owned())
}

pub fn telegram_target_preview(
    chat_id: &database::types::notifications::TelegramChatId,
) -> Result<database::types::notifications::TargetPreview, NotificationValidationError> {
    let preview = format!("api.telegram.org · chat {}", chat_id.as_str());
    database::types::notifications::TargetPreview::parse(&preview)
        .map_err(|_| NotificationValidationError::InvalidKindFields("Telegram chat ID is too long"))
}

pub fn validate_signing_secret(raw: &[u8]) -> Result<(), NotificationValidationError> {
    if raw.is_empty() {
        return Err(NotificationValidationError::EmptySigningSecret);
    }
    if raw.len() > SIGNING_SECRET_BYTES_MAX {
        return Err(NotificationValidationError::SigningSecretTooLong {
            max: SIGNING_SECRET_BYTES_MAX,
        });
    }
    Ok(())
}

#[derive(Clone)]
pub enum DeliveryTarget {
    Telegram {
        bot_token: zeroize::Zeroizing<String>,
        chat_id: database::types::notifications::TelegramChatId,
    },
    Webhook {
        url: zeroize::Zeroizing<String>,
        signing_secret: Option<zeroize::Zeroizing<Vec<u8>>>,
    },
}

impl std::fmt::Debug for DeliveryTarget {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Telegram { chat_id, .. } => formatter
                .debug_struct("DeliveryTarget::Telegram")
                .field("chat_id", chat_id)
                .finish_non_exhaustive(),
            Self::Webhook { signing_secret, .. } => formatter
                .debug_struct("DeliveryTarget::Webhook")
                .field("has_signing_secret", &signing_secret.is_some())
                .finish_non_exhaustive(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryPayload {
    pub event: NotificationEvent,
    pub is_test: bool,
    pub project_slug: String,
    pub repository: String,
    pub run_id: Option<i64>,
    pub ref_name: String,
    pub head_sha: String,
    pub trigger_event: String,
    pub actor: String,
    pub failed_jobs: Vec<String>,
    pub crashed_jobs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum DeliveryResult {
    Succeeded { http_status: u16 },
    PermanentFailure { http_status: Option<u16>, message: String },
    TransientFailure { http_status: Option<u16>, message: String },
}

pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait NotificationSender: Send + Sync {
    fn validate_webhook_target<'a>(
        &'a self,
        url: &'a str,
    ) -> BoxFuture<'a, Result<(), NotificationValidationError>>;

    fn deliver<'a>(
        &'a self,
        target: &'a DeliveryTarget,
        payload: &'a DeliveryPayload,
    ) -> BoxFuture<'a, DeliveryResult>;
}

#[derive(Debug)]
pub enum NotificationError {
    Validation(NotificationValidationError),
    Seal(seal::SealError),
    Open(seal::OpenError),
    Database(database::Error),
    SenderNotConfigured,
}

impl std::fmt::Display for NotificationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Validation(error) => error.fmt(formatter),
            Self::Seal(error) => {
                write!(formatter, "failed to encrypt notification secret: {error}")
            },
            Self::Open(error) => {
                write!(formatter, "failed to decrypt notification secret: {error}")
            },
            Self::Database(error) => error.fmt(formatter),
            Self::SenderNotConfigured => {
                formatter.write_str("outbound notification delivery is not configured")
            },
        }
    }
}

impl std::error::Error for NotificationError {}

impl From<database::Error> for NotificationError {
    fn from(error: database::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Clone)]
pub enum CreateChannelTarget {
    Telegram {
        bot_token: zeroize::Zeroizing<String>,
        chat_id: database::types::notifications::TelegramChatId,
    },
    Webhook {
        url: zeroize::Zeroizing<String>,
        signing_secret: Option<zeroize::Zeroizing<Vec<u8>>>,
    },
}

#[expect(clippy::struct_excessive_bools, reason = "maps directly to channel subscription flags")]
pub struct CreateChannelRequest {
    pub project_id: database::types::ProjectId,
    pub name: database::types::notifications::NotificationChannelName,
    pub target: CreateChannelTarget,
    pub enabled: bool,
    pub notify_on_failure: bool,
    pub notify_on_recovery: bool,
    pub notify_on_fuzz_crash: bool,
    pub branch_pattern: Option<database::types::ci::BranchPattern>,
    pub trigger_events: Vec<database::types::RunTriggerEvent>,
}

#[derive(Clone)]
pub enum SigningSecretChange {
    Keep,
    Clear,
    Replace(zeroize::Zeroizing<Vec<u8>>),
}

#[expect(clippy::struct_excessive_bools, reason = "maps directly to channel subscription flags")]
pub struct UpdateChannelRequest {
    pub project_id: database::types::ProjectId,
    pub channel_id: database::types::NotificationChannelId,
    pub name: database::types::notifications::NotificationChannelName,
    pub rotate_target: Option<zeroize::Zeroizing<String>>,
    pub telegram_chat_id: Option<database::types::notifications::TelegramChatId>,
    pub signing_secret: SigningSecretChange,
    pub enabled: bool,
    pub notify_on_failure: bool,
    pub notify_on_recovery: bool,
    pub notify_on_fuzz_crash: bool,
    pub branch_pattern: Option<database::types::ci::BranchPattern>,
    pub trigger_events: Vec<database::types::RunTriggerEvent>,
}

pub async fn list_project_notification_channels(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
) -> Result<database::queries::notifications::ListNotificationChannelsOutcome, database::Error> {
    assert!(*project_id > 0);
    pool.read(async move |connection| {
        database::queries::notifications::list_project_notification_channels(connection, project_id)
            .await
    })
    .await
}

pub async fn create_project_notification_channel(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    sender: Option<&dyn NotificationSender>,
    request: CreateChannelRequest,
) -> Result<database::queries::notifications::CreateNotificationChannelOutcome, NotificationError> {
    if !request.notify_on_failure && !request.notify_on_recovery && !request.notify_on_fuzz_crash {
        return Err(NotificationError::Validation(NotificationValidationError::NoEventsSelected));
    }
    let (kind, target_bytes, target_preview, telegram_chat_id, secret_ciphertext) =
        match request.target {
            CreateChannelTarget::Telegram { bot_token, chat_id } => {
                let normalized = validate_telegram_bot_token(&bot_token)
                    .map_err(NotificationError::Validation)?;
                let preview =
                    telegram_target_preview(&chat_id).map_err(NotificationError::Validation)?;
                (
                    database::types::notifications::NotificationChannelKind::Telegram,
                    zeroize::Zeroizing::new(normalized.into_bytes()),
                    preview,
                    Some(chat_id),
                    None,
                )
            },
            CreateChannelTarget::Webhook { url, signing_secret } => {
                let parsed = parse_webhook_url(&url).map_err(NotificationError::Validation)?;
                if let Some(sender) = sender {
                    sender
                        .validate_webhook_target(url.trim())
                        .await
                        .map_err(NotificationError::Validation)?;
                }
                let sealed_secret = match signing_secret {
                    Some(secret) => {
                        validate_signing_secret(&secret).map_err(NotificationError::Validation)?;
                        let sealed: seal::Ciphertext<seal::Sensitive> =
                            cipher.seal(&*secret).map_err(NotificationError::Seal)?;
                        Some(database::types::SealedBytea::from(&sealed))
                    },
                    None => None,
                };
                (
                    database::types::notifications::NotificationChannelKind::Webhook,
                    zeroize::Zeroizing::new(url.trim().as_bytes().to_vec()),
                    parsed.preview,
                    None,
                    sealed_secret,
                )
            },
        };
    let sealed_target: seal::Ciphertext<seal::Sensitive> =
        cipher.seal(&*target_bytes).map_err(NotificationError::Seal)?;
    let input = database::queries::notifications::CreateNotificationChannelInput {
        project_id: request.project_id,
        name: request.name,
        kind,
        target_ciphertext: database::types::SealedBytea::from(&sealed_target),
        target_preview,
        telegram_chat_id,
        secret_ciphertext,
        enabled: request.enabled,
        notify_on_failure: request.notify_on_failure,
        notify_on_recovery: request.notify_on_recovery,
        notify_on_fuzz_crash: request.notify_on_fuzz_crash,
        branch_pattern: request.branch_pattern,
        trigger_events: request.trigger_events,
    };
    let outcome = pool
        .write(async move |connection| {
            database::queries::notifications::create_project_notification_channel(
                connection, &input,
            )
            .await
        })
        .await?;
    Ok(outcome)
}

pub async fn update_project_notification_channel(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    sender: Option<&dyn NotificationSender>,
    request: UpdateChannelRequest,
) -> Result<database::queries::notifications::UpdateNotificationChannelOutcome, NotificationError> {
    if !request.notify_on_failure && !request.notify_on_recovery && !request.notify_on_fuzz_crash {
        return Err(NotificationError::Validation(NotificationValidationError::NoEventsSelected));
    }
    let project_id = request.project_id;
    let channel_id = request.channel_id;
    let existing = pool
        .read(async move |connection| {
            database::queries::notifications::get_stored_notification_channel(
                connection, project_id, channel_id,
            )
            .await
        })
        .await?;
    let database::queries::notifications::GetStoredNotificationChannelOutcome::Found(existing) =
        existing
    else {
        return Ok(database::queries::notifications::UpdateNotificationChannelOutcome::NotFound);
    };
    let (target_rotation, telegram_chat_id, target_preview_override, signing_secret) =
        match existing.meta.kind {
            database::types::notifications::NotificationChannelKind::Telegram => {
                if !matches!(request.signing_secret, SigningSecretChange::Keep) {
                    return Err(NotificationError::Validation(
                        NotificationValidationError::InvalidKindFields(
                            "Telegram channels do not support webhook signing secrets",
                        ),
                    ));
                }
                let effective_chat_id = request
                    .telegram_chat_id
                    .clone()
                    .or(existing.meta.telegram_chat_id.clone())
                    .ok_or(NotificationError::Validation(
                        NotificationValidationError::InvalidKindFields(
                            "Telegram channel requires a chat ID",
                        ),
                    ))?;
                let preview = telegram_target_preview(&effective_chat_id)
                    .map_err(NotificationError::Validation)?;
                let rotation = match request.rotate_target {
                    Some(token) => {
                        let normalized = validate_telegram_bot_token(&token)
                            .map_err(NotificationError::Validation)?;
                        let sealed: seal::Ciphertext<seal::Sensitive> =
                            cipher.seal(normalized.as_bytes()).map_err(NotificationError::Seal)?;
                        Some(database::queries::notifications::TargetRotation {
                            target_ciphertext: database::types::SealedBytea::from(&sealed),
                            target_preview: preview.clone(),
                        })
                    },
                    None => None,
                };
                (
                    rotation,
                    Some(effective_chat_id),
                    Some(preview),
                    database::queries::notifications::SigningSecretUpdate::Keep,
                )
            },
            database::types::notifications::NotificationChannelKind::Webhook => {
                if request.telegram_chat_id.is_some() {
                    return Err(NotificationError::Validation(
                        NotificationValidationError::InvalidKindFields(
                            "Webhook channels do not accept a Telegram chat ID",
                        ),
                    ));
                }
                let rotation = match request.rotate_target {
                    Some(url) => {
                        let parsed =
                            parse_webhook_url(&url).map_err(NotificationError::Validation)?;
                        if let Some(sender) = sender {
                            sender
                                .validate_webhook_target(url.trim())
                                .await
                                .map_err(NotificationError::Validation)?;
                        }
                        let sealed: seal::Ciphertext<seal::Sensitive> =
                            cipher.seal(url.trim().as_bytes()).map_err(NotificationError::Seal)?;
                        Some(database::queries::notifications::TargetRotation {
                            target_ciphertext: database::types::SealedBytea::from(&sealed),
                            target_preview: parsed.preview,
                        })
                    },
                    None => None,
                };
                let secret_update = match request.signing_secret {
                    SigningSecretChange::Keep => {
                        database::queries::notifications::SigningSecretUpdate::Keep
                    },
                    SigningSecretChange::Clear => {
                        database::queries::notifications::SigningSecretUpdate::Clear
                    },
                    SigningSecretChange::Replace(secret) => {
                        validate_signing_secret(&secret).map_err(NotificationError::Validation)?;
                        let sealed: seal::Ciphertext<seal::Sensitive> =
                            cipher.seal(&*secret).map_err(NotificationError::Seal)?;
                        database::queries::notifications::SigningSecretUpdate::Replace(
                            database::types::SealedBytea::from(&sealed),
                        )
                    },
                };
                (rotation, None, None, secret_update)
            },
        };
    let input = database::queries::notifications::UpdateNotificationChannelInput {
        project_id: request.project_id,
        channel_id: request.channel_id,
        name: request.name,
        target_rotation,
        telegram_chat_id,
        target_preview_override,
        signing_secret,
        enabled: request.enabled,
        notify_on_failure: request.notify_on_failure,
        notify_on_recovery: request.notify_on_recovery,
        notify_on_fuzz_crash: request.notify_on_fuzz_crash,
        branch_pattern: request.branch_pattern,
        trigger_events: request.trigger_events,
    };
    let outcome = pool
        .write(async move |connection| {
            database::queries::notifications::update_project_notification_channel(
                connection, &input,
            )
            .await
        })
        .await?;
    Ok(outcome)
}

pub async fn delete_project_notification_channel(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    channel_id: database::types::NotificationChannelId,
) -> Result<database::queries::notifications::DeleteNotificationChannelOutcome, database::Error> {
    assert!(*project_id > 0);
    assert!(*channel_id > 0);
    pool.write(async move |connection| {
        database::queries::notifications::delete_project_notification_channel(
            connection, project_id, channel_id,
        )
        .await
    })
    .await
}

pub fn decrypt_delivery_target(
    cipher: &seal::Cipher,
    stored: &database::queries::notifications::StoredNotificationChannel,
) -> Result<DeliveryTarget, NotificationError> {
    let target_raw: Vec<u8> =
        cipher.open(&stored.target_ciphertext).map_err(NotificationError::Open)?;
    let target_bytes = zeroize::Zeroizing::new(target_raw);
    let target_text =
        zeroize::Zeroizing::new(String::from_utf8(target_bytes.to_vec()).map_err(|_| {
            NotificationError::Validation(NotificationValidationError::InvalidUrl(
                "target is not valid UTF-8",
            ))
        })?);
    match stored.meta.kind {
        database::types::notifications::NotificationChannelKind::Telegram => {
            let Some(chat_id) = stored.meta.telegram_chat_id.clone() else {
                return Err(NotificationError::Validation(
                    NotificationValidationError::InvalidKindFields(
                        "Telegram channel missing chat ID",
                    ),
                ));
            };
            Ok(DeliveryTarget::Telegram { bot_token: target_text, chat_id })
        },
        database::types::notifications::NotificationChannelKind::Webhook => {
            let signing_secret = match &stored.secret_ciphertext {
                Some(sealed) => {
                    let bytes = cipher.open(sealed).map_err(NotificationError::Open)?;
                    Some(zeroize::Zeroizing::new(bytes))
                },
                None => None,
            };
            Ok(DeliveryTarget::Webhook { url: target_text, signing_secret })
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum TestNotificationChannelOutcome {
    Delivered { http_status: u16 },
    Failed { http_status: Option<u16>, message: String },
    NotFound,
}

pub async fn test_project_notification_channel(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    sender: Option<&dyn NotificationSender>,
    project_id: database::types::ProjectId,
    channel_id: database::types::NotificationChannelId,
) -> Result<TestNotificationChannelOutcome, NotificationError> {
    let Some(sender) = sender else {
        return Err(NotificationError::SenderNotConfigured);
    };
    let loaded = pool
        .read(async move |connection| {
            let channel = database::queries::notifications::get_stored_notification_channel(
                connection, project_id, channel_id,
            )
            .await?;
            match channel {
                database::queries::notifications::GetStoredNotificationChannelOutcome::Found(
                    channel,
                ) => {
                    let project =
                        database::queries::ci_projects::get_project(connection, project_id).await?;
                    Ok(Some((channel, project)))
                },
                database::queries::notifications::GetStoredNotificationChannelOutcome::NotFound => {
                    Ok(None)
                },
            }
        })
        .await?;
    let Some((channel, project)) = loaded else {
        return Ok(TestNotificationChannelOutcome::NotFound);
    };
    let target = decrypt_delivery_target(cipher, &channel)?;
    let payload = DeliveryPayload {
        event: NotificationEvent::RunFailed,
        is_test: true,
        project_slug: project.slug.as_str().to_owned(),
        repository: format!("{}/{}", project.github_owner.as_str(), project.github_repo.as_str()),
        run_id: None,
        ref_name: format!("refs/heads/{}", &*project.default_branch),
        head_sha: "0000000000000000000000000000000000000000".to_owned(),
        trigger_event: "manual".to_owned(),
        actor: "garimpo".to_owned(),
        failed_jobs: vec!["test-check".to_owned()],
        crashed_jobs: Vec::new(),
    };
    let delivery = sender.deliver(&target, &payload).await;
    let (status, http_status, error_message, outcome) = match delivery {
        DeliveryResult::Succeeded { http_status } => (
            database::types::notifications::NotificationDeliveryStatus::Succeeded,
            i16::try_from(http_status).ok(),
            None,
            TestNotificationChannelOutcome::Delivered { http_status },
        ),
        DeliveryResult::PermanentFailure { http_status, message }
        | DeliveryResult::TransientFailure { http_status, message } => (
            database::types::notifications::NotificationDeliveryStatus::Failed,
            http_status.and_then(|code| i16::try_from(code).ok()),
            Some(message.clone()),
            TestNotificationChannelOutcome::Failed { http_status, message },
        ),
    };
    let recorded = pool
        .write(async move |connection| {
            database::queries::notifications::record_notification_delivery(
                connection,
                channel_id,
                status,
                http_status,
                error_message.as_deref(),
            )
            .await
        })
        .await?;
    match recorded {
        database::queries::notifications::RecordNotificationDeliveryOutcome::Recorded => {},
        database::queries::notifications::RecordNotificationDeliveryOutcome::NotFound => {
            tracing::debug!(
                channel_id = *channel_id,
                "channel deleted before test delivery status could be recorded"
            );
        },
    }
    Ok(outcome)
}

#[must_use]
pub fn channel_matches_run(
    channel: &database::queries::notifications::NotificationChannelMeta,
    ref_name: &database::types::GitRefName,
    trigger_event: database::types::RunTriggerEvent,
) -> bool {
    if !channel.enabled {
        return false;
    }
    if let Some(pattern) = &channel.branch_pattern
        && !pattern.matches_ref(ref_name)
    {
        return false;
    }
    channel.trigger_events.is_empty() || channel.trigger_events.contains(&trigger_event)
}

#[must_use]
pub fn event_for_channel(
    channel: &database::queries::notifications::NotificationChannelMeta,
    state: database::types::RunState,
    has_fuzz_crash: bool,
    previous_terminal_state: Option<database::types::RunState>,
) -> Option<NotificationEvent> {
    if has_fuzz_crash && channel.notify_on_fuzz_crash {
        return Some(NotificationEvent::FuzzCrash);
    }
    match state {
        database::types::RunState::Failed => {
            channel.notify_on_failure.then_some(NotificationEvent::RunFailed)
        },
        database::types::RunState::Succeeded => {
            if channel.notify_on_recovery
                && previous_terminal_state == Some(database::types::RunState::Failed)
            {
                Some(NotificationEvent::RunRecovered)
            } else {
                None
            }
        },
        database::types::RunState::Pending
        | database::types::RunState::Running
        | database::types::RunState::Cancelled => None,
    }
}

pub(crate) async fn enqueue_run_notifications(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
) -> Result<(), database::Error> {
    let Some(eval) =
        database::queries::notifications::load_run_notification_eval(connection, run_id).await?
    else {
        return Ok(());
    };
    if !eval.has_fuzz_crash
        && eval.state != database::types::RunState::Failed
        && !(eval.state == database::types::RunState::Succeeded
            && eval.previous_terminal_state == Some(database::types::RunState::Failed))
    {
        return Ok(());
    }
    let channels =
        database::queries::notifications::list_enabled_notification_channels_for_project(
            connection,
            eval.project_id,
        )
        .await?;
    if channels.is_empty() {
        return Ok(());
    }
    let mut outgoing = Vec::with_capacity(channels.len());
    for channel in &channels {
        if !channel_matches_run(channel, &eval.ref_name, eval.trigger_event) {
            continue;
        }
        let Some(event) = event_for_channel(
            channel,
            eval.state,
            eval.has_fuzz_crash,
            eval.previous_terminal_state,
        ) else {
            continue;
        };
        let message = DeliverNotification { channel_id: *channel.id, run_id: *eval.run_id, event };
        let encoded = crate::outbox::Outgoing::new(&message)
            .unwrap_or_else(|error| unreachable!("DeliverNotification encodes to JSON: {error}"));
        outgoing.push(encoded);
    }
    if !outgoing.is_empty() {
        let ids = crate::outbox::send_many(connection, &outgoing).await?;
        assert_eq!(ids.len(), outgoing.len());
    }
    Ok(())
}

pub(crate) async fn enqueue_runs_notifications(
    connection: &mut database::WriteConnection<'_>,
    run_ids: &[database::types::RunId],
) -> Result<(), database::Error> {
    for &run_id in run_ids {
        enqueue_run_notifications(connection, run_id).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn forbidden_ip_blocks_private_loopback_link_local_metadata_and_ula() {
        let blocked = [
            "127.0.0.1",
            "127.255.255.254",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:10.0.0.5",
        ];
        for raw in blocked {
            let ip: std::net::IpAddr = raw.parse().unwrap();
            assert!(crate::notifications::is_forbidden_ip(ip), "{raw} must be blocked");
        }
        let allowed = ["1.1.1.1", "8.8.8.8", "149.154.167.220", "2606:4700:4700::1111"];
        for raw in allowed {
            let ip: std::net::IpAddr = raw.parse().unwrap();
            assert!(!crate::notifications::is_forbidden_ip(ip), "{raw} must be allowed");
        }
    }

    #[test]
    fn webhook_url_validation_rejects_bad_schemes_and_private_hosts() {
        assert!(matches!(
            crate::notifications::parse_webhook_url("http://hooks.example.com/notify"),
            Err(crate::notifications::NotificationValidationError::InvalidScheme)
        ));
        assert!(matches!(
            crate::notifications::parse_webhook_url("https://127.0.0.1/hook"),
            Err(crate::notifications::NotificationValidationError::ForbiddenAddress(_))
        ));
        assert!(matches!(
            crate::notifications::parse_webhook_url("https://169.254.169.254/latest/meta-data"),
            Err(crate::notifications::NotificationValidationError::ForbiddenAddress(_))
        ));
        assert!(matches!(
            crate::notifications::parse_webhook_url("https://localhost/hook"),
            Err(crate::notifications::NotificationValidationError::ForbiddenAddress(_))
        ));
        assert!(matches!(
            crate::notifications::parse_webhook_url("https://user:pass@hooks.example.com/hook"),
            Err(crate::notifications::NotificationValidationError::InvalidUrl(_))
        ));
        let parsed =
            crate::notifications::parse_webhook_url("https://hooks.example.com/secret/token?a=1")
                .unwrap();
        assert_eq!(parsed.host, "hooks.example.com");
        assert_eq!(parsed.port, 443);
        assert_eq!(parsed.preview.as_str(), "https://hooks.example.com/••••");
        assert!(!parsed.preview.as_str().contains("secret"));
    }

    #[test]
    fn telegram_bot_token_validation_and_masking() {
        assert!(crate::notifications::validate_telegram_bot_token("not-a-token").is_err());
        assert!(crate::notifications::validate_telegram_bot_token("abc:1234567890123456").is_err());
        assert!(crate::notifications::validate_telegram_bot_token("12345:short").is_err());
        let valid = "123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw";
        assert_eq!(crate::notifications::validate_telegram_bot_token(valid).unwrap(), valid);
        let chat_id =
            database::types::notifications::TelegramChatId::parse("-1001234567890").unwrap();
        let preview = crate::notifications::telegram_target_preview(&chat_id).unwrap();
        assert_eq!(preview.as_str(), "api.telegram.org · chat -1001234567890");
        assert!(!preview.as_str().contains("AAHdq"));
    }
}
