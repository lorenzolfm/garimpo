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

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeliverWorkerGateAlert {
    pub channel_id: i64,
    pub worker_id: i64,
    pub worker_name: String,
    pub gate_reason: String,
    pub gated_since_rfc3339: String,
    pub disk_free_mib: i64,
}

impl crate::outbox::Message for DeliverWorkerGateAlert {
    const ADDRESS: crate::outbox::Address =
        crate::outbox::Address::new("deliver-worker-gate-alert");
    const KIND: crate::outbox::Kind = crate::outbox::Kind::Lasting;
    const CONCURRENCY: crate::outbox::Concurrency = crate::outbox::Concurrency::Serial;
}

pub const WORKER_DISK_GATE_ALERT_AFTER: std::time::Duration =
    database::queries::ci_workers::WORKER_DISK_GATE_ALERT_AFTER_DEFAULT;

const WORKER_DISK_GATE_ALERT_BATCH: std::num::NonZeroU16 = match std::num::NonZeroU16::new(64) {
    Some(value) => value,
    None => unreachable!(),
};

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
            let [first, second, ..] = v6.segments();
            let global_unicast = (first & 0xe000) == 0x2000;
            let protocol_assignment = first == 0x2001 && second < 0x0200;
            let documentation =
                (first == 0x2001 && second == 0x0db8) || (first == 0x3fff && second < 0x1000);
            let embeds_ipv4 = first == 0x2002;
            !global_unicast || protocol_assignment || documentation || embeds_ipv4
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

pub fn validate_telegram_bot_token(raw: &str) -> Result<&str, NotificationValidationError> {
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
    Ok(trimmed)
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
    pub project_slug: String,
    pub repository: String,
    pub run_id: Option<database::types::RunId>,
    pub ref_name: String,
    pub head_sha: String,
    pub trigger_event: String,
    pub actor: String,
    pub failed_jobs: Vec<String>,
    pub crashed_jobs: Vec<String>,
}

impl DeliveryPayload {
    #[must_use]
    pub const fn is_test(&self) -> bool {
        self.run_id.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum DeliveryResult {
    Succeeded {
        http_status: database::types::notifications::DeliveryHttpStatus,
    },
    PermanentFailure {
        http_status: Option<database::types::notifications::DeliveryHttpStatus>,
        message: String,
    },
    TransientFailure {
        http_status: Option<database::types::notifications::DeliveryHttpStatus>,
        message: String,
    },
}

impl DeliveryResult {
    #[must_use]
    pub fn into_outcome(self) -> database::queries::notifications::DeliveryOutcome {
        match self {
            Self::Succeeded { http_status } => {
                database::queries::notifications::DeliveryOutcome::Succeeded { http_status }
            },
            Self::PermanentFailure { http_status, message }
            | Self::TransientFailure { http_status, message } => {
                database::queries::notifications::DeliveryOutcome::Failed {
                    http_status,
                    error: message,
                }
            },
        }
    }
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

fn seal_bytes(
    cipher: &seal::Cipher,
    plaintext: &[u8],
) -> Result<database::types::SealedBytea<seal::Sensitive>, NotificationError> {
    assert_ne!(plaintext, b"");
    let sealed: seal::Ciphertext<seal::Sensitive> =
        cipher.seal(plaintext).map_err(NotificationError::Seal)?;
    Ok(database::types::SealedBytea::from(&sealed))
}

fn seal_bot_token(
    cipher: &seal::Cipher,
    raw: &str,
) -> Result<database::types::SealedBytea<seal::Sensitive>, NotificationError> {
    let bot_token = validate_telegram_bot_token(raw).map_err(NotificationError::Validation)?;
    seal_bytes(cipher, bot_token.as_bytes())
}

fn seal_signing_secret(
    cipher: &seal::Cipher,
    raw: &[u8],
) -> Result<database::types::SealedBytea<seal::Sensitive>, NotificationError> {
    validate_signing_secret(raw).map_err(NotificationError::Validation)?;
    seal_bytes(cipher, raw)
}

async fn seal_webhook_url(
    cipher: &seal::Cipher,
    sender: Option<&dyn NotificationSender>,
    raw: &str,
) -> Result<database::queries::notifications::WebhookUrlUpdate, NotificationError> {
    let url = raw.trim();
    let parsed = parse_webhook_url(url).map_err(NotificationError::Validation)?;
    if let Some(sender) = sender {
        sender.validate_webhook_target(url).await.map_err(NotificationError::Validation)?;
    }
    Ok(database::queries::notifications::WebhookUrlUpdate {
        url: seal_bytes(cipher, url.as_bytes())?,
        target_preview: parsed.preview,
    })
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
    let (target, target_preview) = match request.target {
        CreateChannelTarget::Telegram { bot_token, chat_id } => {
            let target_preview =
                telegram_target_preview(&chat_id).map_err(NotificationError::Validation)?;
            let bot_token = seal_bot_token(cipher, &bot_token)?;
            let target = database::queries::notifications::StoredChannelTarget::Telegram {
                bot_token,
                chat_id,
            };
            (target, target_preview)
        },
        CreateChannelTarget::Webhook { url, signing_secret } => {
            let signing_secret =
                signing_secret.map(|secret| seal_signing_secret(cipher, &secret)).transpose()?;
            let sealed = seal_webhook_url(cipher, sender, &url).await?;
            let target = database::queries::notifications::StoredChannelTarget::Webhook {
                url: sealed.url,
                signing_secret,
            };
            (target, sealed.target_preview)
        },
    };
    let input = database::queries::notifications::CreateNotificationChannelInput {
        project_id: request.project_id,
        name: request.name,
        target,
        target_preview,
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
    let target = match existing.target {
        database::queries::notifications::StoredChannelTarget::Telegram { .. } => {
            if !matches!(request.signing_secret, SigningSecretChange::Keep) {
                return Err(NotificationError::Validation(
                    NotificationValidationError::InvalidKindFields(
                        "Telegram channels do not support webhook signing secrets",
                    ),
                ));
            }
            let chat = match request.telegram_chat_id {
                Some(chat_id) => {
                    let target_preview =
                        telegram_target_preview(&chat_id).map_err(NotificationError::Validation)?;
                    Some(database::queries::notifications::TelegramChatUpdate {
                        chat_id,
                        target_preview,
                    })
                },
                None => None,
            };
            let bot_token = request
                .rotate_target
                .map(|bot_token| seal_bot_token(cipher, &bot_token))
                .transpose()?;
            database::queries::notifications::ChannelTargetUpdate::Telegram { bot_token, chat }
        },
        database::queries::notifications::StoredChannelTarget::Webhook { .. } => {
            if request.telegram_chat_id.is_some() {
                return Err(NotificationError::Validation(
                    NotificationValidationError::InvalidKindFields(
                        "Webhook channels do not accept a Telegram chat ID",
                    ),
                ));
            }
            let signing_secret = match request.signing_secret {
                SigningSecretChange::Keep => {
                    database::queries::notifications::SigningSecretUpdate::Keep
                },
                SigningSecretChange::Clear => {
                    database::queries::notifications::SigningSecretUpdate::Clear
                },
                SigningSecretChange::Replace(secret) => {
                    database::queries::notifications::SigningSecretUpdate::Replace(
                        seal_signing_secret(cipher, &secret)?,
                    )
                },
            };
            let url = match request.rotate_target {
                Some(url) => Some(seal_webhook_url(cipher, sender, &url).await?),
                None => None,
            };
            database::queries::notifications::ChannelTargetUpdate::Webhook { url, signing_secret }
        },
    };
    let input = database::queries::notifications::UpdateNotificationChannelInput {
        project_id: request.project_id,
        channel_id: request.channel_id,
        name: request.name,
        target,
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

fn open_text(
    cipher: &seal::Cipher,
    sealed: &database::types::SealedBytea<seal::Sensitive>,
) -> Result<zeroize::Zeroizing<String>, NotificationError> {
    let opened: Vec<u8> = cipher.open(sealed).map_err(NotificationError::Open)?;
    match String::from_utf8(opened) {
        Ok(text) => Ok(zeroize::Zeroizing::new(text)),
        Err(error) => {
            drop(zeroize::Zeroizing::new(error.into_bytes()));
            Err(NotificationError::Validation(NotificationValidationError::InvalidUrl(
                "target is not valid UTF-8",
            )))
        },
    }
}

pub fn decrypt_delivery_target(
    cipher: &seal::Cipher,
    stored: &database::queries::notifications::StoredChannelTarget,
) -> Result<DeliveryTarget, NotificationError> {
    match stored {
        database::queries::notifications::StoredChannelTarget::Telegram { bot_token, chat_id } => {
            Ok(DeliveryTarget::Telegram {
                bot_token: open_text(cipher, bot_token)?,
                chat_id: chat_id.clone(),
            })
        },
        database::queries::notifications::StoredChannelTarget::Webhook { url, signing_secret } => {
            let signing_secret = match signing_secret {
                Some(sealed) => {
                    let opened: Vec<u8> = cipher.open(sealed).map_err(NotificationError::Open)?;
                    Some(zeroize::Zeroizing::new(opened))
                },
                None => None,
            };
            Ok(DeliveryTarget::Webhook { url: open_text(cipher, url)?, signing_secret })
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum TestNotificationChannelOutcome {
    Tested(database::queries::notifications::DeliveryOutcome),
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
    let target = decrypt_delivery_target(cipher, &channel.target)?;
    let payload = DeliveryPayload {
        event: NotificationEvent::RunFailed,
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
    let outcome = sender.deliver(&target, &payload).await.into_outcome();
    let delivered = outcome.clone();
    let recorded = pool
        .write(async move |connection| {
            database::queries::notifications::record_notification_delivery(
                connection, channel_id, &delivered,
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
    Ok(TestNotificationChannelOutcome::Tested(outcome))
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
    previous_concluded_state: Option<database::types::RunState>,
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
                && previous_concluded_state == Some(database::types::RunState::Failed)
            {
                Some(NotificationEvent::RunRecovered)
            } else {
                None
            }
        },
        database::types::RunState::Held
        | database::types::RunState::Pending
        | database::types::RunState::Waiting
        | database::types::RunState::Running
        | database::types::RunState::Cancelled => None,
    }
}

fn append_run_outgoing_notifications(
    outgoing: &mut Vec<crate::outbox::Outgoing>,
    run: &database::queries::notifications::RunNotificationMeta,
    matching: &[&database::queries::notifications::NotificationChannelMeta],
    has_fuzz_crash: bool,
    previous_concluded_state: Option<database::queries::notifications::ConcludedRunState>,
) {
    assert!(run.state.is_terminal());
    let previous_state = previous_concluded_state
        .map(database::queries::notifications::ConcludedRunState::into_run_state);
    for &channel in matching {
        assert!(channel.enabled);
        let Some(event) = event_for_channel(channel, run.state, has_fuzz_crash, previous_state)
        else {
            continue;
        };
        let message = DeliverNotification { channel_id: *channel.id, run_id: *run.run_id, event };
        let encoded = crate::outbox::Outgoing::new(&message)
            .unwrap_or_else(|error| unreachable!("DeliverNotification encodes to JSON: {error}"));
        outgoing.push(encoded);
    }
}

pub(crate) async fn enqueue_run_notifications(
    connection: &mut database::WriteConnection<'_>,
    run_id: database::types::RunId,
    project_id: database::types::ProjectId,
) -> Result<(), database::Error> {
    assert!(*run_id > 0);
    assert!(*project_id > 0);
    let channels =
        database::queries::notifications::list_enabled_notification_channels_for_project(
            connection, project_id,
        )
        .await?;
    if channels.is_empty() {
        return Ok(());
    }
    let Some(run) =
        database::queries::notifications::load_run_notification_meta(connection, run_id).await?
    else {
        return Ok(());
    };
    assert_eq!(run.project_id, project_id);
    assert!(run.state.is_terminal());
    let matching: Vec<&database::queries::notifications::NotificationChannelMeta> = channels
        .iter()
        .filter(|channel| channel_matches_run(channel, &run.ref_name, run.trigger_event))
        .collect();
    if matching.is_empty() {
        return Ok(());
    }
    let needs_fuzz_crash = run.state != database::types::RunState::Succeeded
        && matching.iter().any(|channel| channel.notify_on_fuzz_crash);
    let has_fuzz_crash = needs_fuzz_crash
        && database::queries::notifications::run_has_crashed_job(connection, run.run_id).await?;
    let needs_recovery = run.state == database::types::RunState::Succeeded
        && matching.iter().any(|channel| channel.notify_on_recovery);
    let previous_concluded_state = if needs_recovery {
        database::queries::notifications::load_previous_concluded_state(
            connection,
            run.project_id,
            &run.ref_name,
            run.run_id,
        )
        .await?
    } else {
        None
    };
    let mut outgoing = Vec::with_capacity(matching.len());
    append_run_outgoing_notifications(
        &mut outgoing,
        &run,
        &matching,
        has_fuzz_crash,
        previous_concluded_state,
    );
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
    if run_ids.is_empty() {
        return Ok(());
    }
    assert!(run_ids.iter().all(|run_id| **run_id > 0));
    let mut seen_run_ids = std::collections::HashSet::with_capacity(run_ids.len());
    let unique_run_ids: Vec<database::types::RunId> =
        run_ids.iter().copied().filter(|run_id| seen_run_ids.insert(*run_id)).collect();
    assert!(
        unique_run_ids.len()
            <= usize::from(database::queries::notifications::NOTIFICATION_BATCH_RUNS_MAX),
        "unique_run_ids len {} exceeds NOTIFICATION_BATCH_RUNS_MAX",
        unique_run_ids.len()
    );
    let runs =
        database::queries::notifications::load_runs_notification_meta(connection, &unique_run_ids)
            .await?;
    assert!(runs.len() <= unique_run_ids.len());
    if runs.is_empty() {
        return Ok(());
    }
    let mut seen_project_ids = std::collections::HashSet::with_capacity(runs.len());
    let mut project_ids = Vec::with_capacity(runs.len());
    let mut runs_by_id = std::collections::HashMap::with_capacity(runs.len());
    for run in runs {
        assert!(run.state.is_terminal());
        if seen_project_ids.insert(run.project_id) {
            project_ids.push(run.project_id);
        }
        runs_by_id.insert(run.run_id, run);
    }
    let channels =
        database::queries::notifications::list_enabled_notification_channels_for_projects(
            connection,
            &project_ids,
        )
        .await?;
    if channels.is_empty() {
        return Ok(());
    }
    let mut channels_by_project: std::collections::HashMap<
        database::types::ProjectId,
        Vec<database::queries::notifications::NotificationChannelMeta>,
    > = std::collections::HashMap::with_capacity(project_ids.len());
    for channel in channels {
        assert!(channel.enabled);
        channels_by_project.entry(channel.project_id).or_default().push(channel);
    }
    let mut matched_runs = Vec::with_capacity(runs_by_id.len());
    let mut crash_check_run_ids = Vec::new();
    let mut recovery_check_run_ids = Vec::new();
    let mut outgoing_capacity = 0_usize;
    for &run_id in &unique_run_ids {
        let Some(run) = runs_by_id.get(&run_id) else {
            continue;
        };
        let Some(project_channels) = channels_by_project.get(&run.project_id) else {
            continue;
        };
        let matching: Vec<&database::queries::notifications::NotificationChannelMeta> =
            project_channels
                .iter()
                .filter(|channel| channel_matches_run(channel, &run.ref_name, run.trigger_event))
                .collect();
        if matching.is_empty() {
            continue;
        }
        if run.state != database::types::RunState::Succeeded
            && matching.iter().any(|channel| channel.notify_on_fuzz_crash)
        {
            crash_check_run_ids.push(run.run_id);
        }
        if run.state == database::types::RunState::Succeeded
            && matching.iter().any(|channel| channel.notify_on_recovery)
        {
            recovery_check_run_ids.push(run.run_id);
        }
        outgoing_capacity = outgoing_capacity.saturating_add(matching.len());
        matched_runs.push((run, matching));
    }
    if matched_runs.is_empty() {
        return Ok(());
    }
    let crashed_run_ids: std::collections::HashSet<database::types::RunId> = if crash_check_run_ids
        .is_empty()
    {
        std::collections::HashSet::new()
    } else {
        database::queries::notifications::load_crashed_job_run_ids(connection, &crash_check_run_ids)
            .await?
            .into_iter()
            .collect()
    };
    let previous_states: std::collections::HashMap<
        database::types::RunId,
        database::queries::notifications::ConcludedRunState,
    > = if recovery_check_run_ids.is_empty() {
        std::collections::HashMap::new()
    } else {
        database::queries::notifications::load_previous_concluded_states(
            connection,
            &recovery_check_run_ids,
        )
        .await?
        .into_iter()
        .map(|entry| (entry.run_id, entry.previous_state))
        .collect()
    };
    let mut outgoing = Vec::with_capacity(outgoing_capacity);
    for (run, matching) in matched_runs {
        let has_fuzz_crash = crashed_run_ids.contains(&run.run_id);
        let previous_concluded_state = previous_states.get(&run.run_id).copied();
        append_run_outgoing_notifications(
            &mut outgoing,
            run,
            &matching,
            has_fuzz_crash,
            previous_concluded_state,
        );
    }
    if !outgoing.is_empty() {
        let ids = crate::outbox::send_many(connection, &outgoing).await?;
        assert_eq!(ids.len(), outgoing.len());
    }
    Ok(())
}

pub async fn alert_long_disk_gated_workers(
    pool: &database::Pool,
) -> Result<usize, database::Error> {
    alert_long_disk_gated_workers_after(pool, WORKER_DISK_GATE_ALERT_AFTER).await
}

pub async fn alert_long_disk_gated_workers_after(
    pool: &database::Pool,
    gated_for: std::time::Duration,
) -> Result<usize, database::Error> {
    let alerts = pool
        .write(async move |connection| {
            let claimed = database::queries::ci_workers::claim_workers_for_disk_gate_alert(
                connection,
                gated_for,
                WORKER_DISK_GATE_ALERT_BATCH,
            )
            .await?;
            assert!(claimed.len() <= usize::from(WORKER_DISK_GATE_ALERT_BATCH.get()));
            if claimed.is_empty() {
                return Ok(Vec::new());
            }
            let channels =
                database::queries::notifications::list_enabled_fleet_alert_channels(connection)
                    .await?;
            assert!(
                channels.len()
                    <= usize::from(database::queries::notifications::FLEET_ALERT_CHANNELS_MAX)
            );
            let mut seen_targets = std::collections::BTreeSet::new();
            let distinct_channels: Vec<database::types::NotificationChannelId> = channels
                .into_iter()
                .filter(|channel| {
                    seen_targets.insert((channel.kind, channel.target_preview.as_str().to_owned()))
                })
                .map(|channel| channel.id)
                .collect();
            let mut outgoing = Vec::with_capacity(claimed.len() * distinct_channels.len());
            for alert in &claimed {
                let gated_since_rfc3339 = alert
                    .gated_since
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_else(|_| alert.gated_since.to_string());
                for &channel_id in &distinct_channels {
                    let message = DeliverWorkerGateAlert {
                        channel_id: *channel_id,
                        worker_id: *alert.worker_id,
                        worker_name: alert.worker_name.as_str().to_owned(),
                        gate_reason: alert.reason.as_str().to_owned(),
                        gated_since_rfc3339: gated_since_rfc3339.clone(),
                        disk_free_mib: *alert.disk_free_mib,
                    };
                    let encoded = crate::outbox::Outgoing::new(&message).unwrap_or_else(|error| {
                        unreachable!("DeliverWorkerGateAlert encodes to JSON: {error}")
                    });
                    outgoing.push(encoded);
                }
            }
            if !outgoing.is_empty() {
                let ids = crate::outbox::send_many(connection, &outgoing).await?;
                assert_eq!(ids.len(), outgoing.len());
            }
            Ok(claimed)
        })
        .await?;
    for alert in &alerts {
        tracing::warn!(
            worker_id = *alert.worker_id,
            worker = alert.worker_name.as_str(),
            reason = alert.reason.as_str(),
            gated_since = %alert.gated_since,
            disk_free_mib = *alert.disk_free_mib,
            "worker has been gated for disk longer than threshold; sent alert"
        );
    }
    Ok(alerts.len())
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
            "::127.0.0.1",
            "64:ff9b::a00:1",
            "2001::1",
            "2001:db8::1",
            "2002:7f00:1::1",
            "3fff::1",
            "ff02::1",
        ];
        for raw in blocked {
            let ip: std::net::IpAddr = raw.parse().unwrap();
            assert!(crate::notifications::is_forbidden_ip(ip), "{raw} must be blocked");
        }
        let allowed =
            ["1.1.1.1", "8.8.8.8", "149.154.167.220", "2606:4700:4700::1111", "2a00:1450::1"];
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
