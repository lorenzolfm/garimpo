use crate::Run as _;
use diesel::BoolExpressionMethods as _;
use diesel::ExpressionMethods as _;
use diesel::QueryDsl as _;
use diesel::SelectableHelper as _;

pair_not_equal!(
    crate::schema::project_notification_channels::table,
    crate::schema::projects::table
);

pub const CHANNELS_PER_PROJECT_MAX: u16 = 20;
pub const NOTIFICATION_BATCH_RUNS_MAX: u16 = 512;
pub const NOTIFICATION_BATCH_PROJECTS_MAX: u16 = NOTIFICATION_BATCH_RUNS_MAX;

const _: () = assert!(CHANNELS_PER_PROJECT_MAX >= 1);
const _: () = assert!(NOTIFICATION_BATCH_RUNS_MAX >= 1);
const _: () = assert!(NOTIFICATION_BATCH_RUNS_MAX >= crate::queries::ci_runs::RUN_JOBS_MAX);
const _: () = assert!(NOTIFICATION_BATCH_RUNS_MAX >= crate::queries::runs::BATCH_TICK_LIMIT);
const _: () =
    assert!(NOTIFICATION_BATCH_RUNS_MAX >= crate::queries::schedules::SLOT_TICK_LIMIT_MAX);
const _: () = assert!(NOTIFICATION_BATCH_PROJECTS_MAX <= u16::MAX / CHANNELS_PER_PROJECT_MAX);
const _: () =
    assert!(NOTIFICATION_BATCH_PROJECTS_MAX.checked_mul(CHANNELS_PER_PROJECT_MAX).is_some());

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelTargetMeta {
    Telegram { chat_id: crate::types::notifications::TelegramChatId },
    Webhook { has_signing_secret: bool },
}

impl ChannelTargetMeta {
    fn from_columns(
        id: crate::types::NotificationChannelId,
        kind: crate::types::notifications::NotificationChannelKind,
        telegram_chat_id: Option<crate::types::notifications::TelegramChatId>,
        has_signing_secret: bool,
    ) -> Self {
        match (kind, telegram_chat_id, has_signing_secret) {
            (
                crate::types::notifications::NotificationChannelKind::Telegram,
                Some(chat_id),
                false,
            ) => Self::Telegram { chat_id },
            (
                crate::types::notifications::NotificationChannelKind::Webhook,
                None,
                has_signing_secret,
            ) => Self::Webhook { has_signing_secret },
            (kind, chat_id, has_signing_secret) => unreachable!(
                "notification channel {}: {kind:?}, {chat_id:?}, signing {has_signing_secret}",
                *id
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryOutcome {
    Succeeded { http_status: crate::types::notifications::DeliveryHttpStatus },
    Failed { http_status: Option<crate::types::notifications::DeliveryHttpStatus>, error: String },
}

impl DeliveryOutcome {
    #[must_use]
    pub const fn status(&self) -> crate::types::notifications::NotificationDeliveryStatus {
        match self {
            Self::Succeeded { .. } => {
                crate::types::notifications::NotificationDeliveryStatus::Succeeded
            },
            Self::Failed { .. } => crate::types::notifications::NotificationDeliveryStatus::Failed,
        }
    }

    #[must_use]
    pub const fn http_status(&self) -> Option<crate::types::notifications::DeliveryHttpStatus> {
        match self {
            Self::Succeeded { http_status } => Some(*http_status),
            Self::Failed { http_status, .. } => *http_status,
        }
    }

    #[must_use]
    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Succeeded { .. } => None,
            Self::Failed { error, .. } => Some(error),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastDelivery {
    pub at: time::OffsetDateTime,
    pub outcome: DeliveryOutcome,
}

impl LastDelivery {
    fn from_columns(
        id: crate::types::NotificationChannelId,
        at: Option<time::OffsetDateTime>,
        status: Option<crate::types::notifications::NotificationDeliveryStatus>,
        http_status: Option<crate::types::notifications::DeliveryHttpStatus>,
        error: Option<String>,
    ) -> Option<Self> {
        let (at, outcome) = match (at, status, http_status, error) {
            (None, None, None, None) => return None,
            (
                Some(at),
                Some(crate::types::notifications::NotificationDeliveryStatus::Succeeded),
                Some(http_status),
                None,
            ) => (at, DeliveryOutcome::Succeeded { http_status }),
            (
                Some(at),
                Some(crate::types::notifications::NotificationDeliveryStatus::Failed),
                http_status,
                Some(error),
            ) => (at, DeliveryOutcome::Failed { http_status, error }),
            (at, status, http_status, error) => unreachable!(
                "notification channel {}: {at:?}, {status:?}, {http_status:?}, {error:?}",
                *id
            ),
        };
        Some(Self { at, outcome })
    }
}

#[expect(clippy::struct_excessive_bools, reason = "maps directly to SQL boolean columns")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationChannelMeta {
    pub id: crate::types::NotificationChannelId,
    pub project_id: crate::types::ProjectId,
    pub name: crate::types::notifications::NotificationChannelName,
    pub target: ChannelTargetMeta,
    pub target_preview: crate::types::notifications::TargetPreview,
    pub enabled: bool,
    pub notify_on_failure: bool,
    pub notify_on_recovery: bool,
    pub notify_on_fuzz_crash: bool,
    pub branch_pattern: Option<crate::types::ci::BranchPattern>,
    pub trigger_events: Vec<crate::types::RunTriggerEvent>,
    pub last_delivery: Option<LastDelivery>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[expect(clippy::struct_excessive_bools, reason = "maps directly to SQL boolean columns")]
#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::project_notification_channels,
    check_for_backend(diesel::pg::Pg)
)]
struct NotificationChannelMetaRow {
    id: crate::types::NotificationChannelId,
    project_id: crate::types::ProjectId,
    name: crate::types::notifications::NotificationChannelName,
    kind: crate::types::notifications::NotificationChannelKind,
    target_preview: crate::types::notifications::TargetPreview,
    telegram_chat_id: Option<crate::types::notifications::TelegramChatId>,
    has_signing_secret: bool,
    enabled: bool,
    notify_on_failure: bool,
    notify_on_recovery: bool,
    notify_on_fuzz_crash: bool,
    branch_pattern: Option<crate::types::ci::BranchPattern>,
    trigger_events: Vec<Option<crate::types::RunTriggerEvent>>,
    last_delivery_at: Option<time::OffsetDateTime>,
    last_delivery_status: Option<crate::types::notifications::NotificationDeliveryStatus>,
    last_delivery_http_status: Option<crate::types::notifications::DeliveryHttpStatus>,
    last_delivery_error: Option<String>,
    created_at: time::OffsetDateTime,
    updated_at: time::OffsetDateTime,
}

impl From<NotificationChannelMetaRow> for NotificationChannelMeta {
    fn from(row: NotificationChannelMetaRow) -> Self {
        Self {
            id: row.id,
            project_id: row.project_id,
            name: row.name,
            target: ChannelTargetMeta::from_columns(
                row.id,
                row.kind,
                row.telegram_chat_id,
                row.has_signing_secret,
            ),
            target_preview: row.target_preview,
            enabled: row.enabled,
            notify_on_failure: row.notify_on_failure,
            notify_on_recovery: row.notify_on_recovery,
            notify_on_fuzz_crash: row.notify_on_fuzz_crash,
            branch_pattern: row.branch_pattern,
            trigger_events: row.trigger_events.into_iter().flatten().collect(),
            last_delivery: LastDelivery::from_columns(
                row.id,
                row.last_delivery_at,
                row.last_delivery_status,
                row.last_delivery_http_status,
                row.last_delivery_error,
            ),
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StoredChannelTarget {
    Telegram {
        bot_token: crate::types::SealedBytea<seal::Sensitive>,
        chat_id: crate::types::notifications::TelegramChatId,
    },
    Webhook {
        url: crate::types::SealedBytea<seal::Sensitive>,
        signing_secret: Option<crate::types::SealedBytea<seal::Sensitive>>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredNotificationChannel {
    pub enabled: bool,
    pub target: StoredChannelTarget,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::project_notification_channels,
    check_for_backend(diesel::pg::Pg)
)]
struct StoredNotificationChannelRow {
    id: crate::types::NotificationChannelId,
    name: crate::types::notifications::NotificationChannelName,
    kind: crate::types::notifications::NotificationChannelKind,
    target_ciphertext: crate::types::SealedBytea<seal::Sensitive>,
    target_preview: crate::types::notifications::TargetPreview,
    telegram_chat_id: Option<crate::types::notifications::TelegramChatId>,
    secret_ciphertext: Option<crate::types::SealedBytea<seal::Sensitive>>,
    enabled: bool,
}

impl From<StoredNotificationChannelRow> for StoredNotificationChannel {
    fn from(row: StoredNotificationChannelRow) -> Self {
        let has_signing_secret = row.secret_ciphertext.is_some();
        let target = match ChannelTargetMeta::from_columns(
            row.id,
            row.kind,
            row.telegram_chat_id,
            has_signing_secret,
        ) {
            ChannelTargetMeta::Telegram { chat_id } => {
                StoredChannelTarget::Telegram { bot_token: row.target_ciphertext, chat_id }
            },
            ChannelTargetMeta::Webhook { .. } => StoredChannelTarget::Webhook {
                url: row.target_ciphertext,
                signing_secret: row.secret_ciphertext,
            },
        };
        Self { enabled: row.enabled, target }
    }
}

#[expect(clippy::struct_excessive_bools, reason = "maps directly to SQL boolean columns")]
#[derive(Debug, Clone)]
pub struct CreateNotificationChannelInput {
    pub project_id: crate::types::ProjectId,
    pub name: crate::types::notifications::NotificationChannelName,
    pub target: StoredChannelTarget,
    pub target_preview: crate::types::notifications::TargetPreview,
    pub enabled: bool,
    pub notify_on_failure: bool,
    pub notify_on_recovery: bool,
    pub notify_on_fuzz_crash: bool,
    pub branch_pattern: Option<crate::types::ci::BranchPattern>,
    pub trigger_events: Vec<crate::types::RunTriggerEvent>,
}

#[derive(Debug, Clone)]
pub enum SigningSecretUpdate {
    Keep,
    Clear,
    Replace(crate::types::SealedBytea<seal::Sensitive>),
}

#[derive(Debug, Clone)]
pub struct TelegramChatUpdate {
    pub chat_id: crate::types::notifications::TelegramChatId,
    pub target_preview: crate::types::notifications::TargetPreview,
}

#[derive(Debug, Clone)]
pub struct WebhookUrlUpdate {
    pub url: crate::types::SealedBytea<seal::Sensitive>,
    pub target_preview: crate::types::notifications::TargetPreview,
}

#[derive(Debug, Clone)]
pub enum ChannelTargetUpdate {
    Telegram {
        bot_token: Option<crate::types::SealedBytea<seal::Sensitive>>,
        chat: Option<TelegramChatUpdate>,
    },
    Webhook {
        url: Option<WebhookUrlUpdate>,
        signing_secret: SigningSecretUpdate,
    },
}

#[expect(clippy::struct_excessive_bools, reason = "maps directly to SQL boolean columns")]
#[derive(Debug, Clone)]
pub struct UpdateNotificationChannelInput {
    pub project_id: crate::types::ProjectId,
    pub channel_id: crate::types::NotificationChannelId,
    pub name: crate::types::notifications::NotificationChannelName,
    pub target: ChannelTargetUpdate,
    pub enabled: bool,
    pub notify_on_failure: bool,
    pub notify_on_recovery: bool,
    pub notify_on_fuzz_crash: bool,
    pub branch_pattern: Option<crate::types::ci::BranchPattern>,
    pub trigger_events: Vec<crate::types::RunTriggerEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ListNotificationChannelsOutcome {
    Listed(Vec<NotificationChannelMeta>),
    ProjectNotFound,
}

#[expect(clippy::large_enum_variant, reason = "Created is the common path")]
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CreateNotificationChannelOutcome {
    Created(NotificationChannelMeta),
    AlreadyExists,
    ProjectNotFound,
    LimitReached,
}

#[expect(clippy::large_enum_variant, reason = "Updated is the common path")]
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum UpdateNotificationChannelOutcome {
    Updated(NotificationChannelMeta),
    AlreadyExists,
    NotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum DeleteNotificationChannelOutcome {
    Deleted,
    NotFound,
}

#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub enum GetStoredNotificationChannelOutcome {
    Found(Box<StoredNotificationChannel>),
    NotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum RecordNotificationDeliveryOutcome {
    Recorded,
    NotFound,
}

fn dedup_trigger_events(
    events: &[crate::types::RunTriggerEvent],
) -> Vec<Option<crate::types::RunTriggerEvent>> {
    let mut unique = Vec::with_capacity(events.len());
    for &event in events {
        if !unique.contains(&event) {
            unique.push(event);
        }
    }
    unique.into_iter().map(Some).collect()
}

pub async fn list_project_notification_channels(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<ListNotificationChannelsOutcome, crate::Error> {
    assert!(*project_id > 0);
    let exists: Option<crate::types::ProjectId> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(project_id))
        .select(crate::schema::projects::id)
        .load_at_most_one(connection)
        .await?;
    if exists.is_none() {
        return Ok(ListNotificationChannelsOutcome::ProjectNotFound);
    }
    let rows: Vec<NotificationChannelMetaRow> = crate::schema::project_notification_channels::table
        .filter(crate::schema::project_notification_channels::project_id.eq(project_id))
        .select(NotificationChannelMetaRow::as_select())
        .order((
            crate::schema::project_notification_channels::name.asc(),
            crate::schema::project_notification_channels::id.asc(),
        ))
        .load_at_most(connection, CHANNELS_PER_PROJECT_MAX)
        .await?;
    assert!(rows.len() <= usize::from(CHANNELS_PER_PROJECT_MAX));
    Ok(ListNotificationChannelsOutcome::Listed(
        rows.into_iter().map(NotificationChannelMeta::from).collect(),
    ))
}

pub async fn list_enabled_notification_channels_for_project(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<NotificationChannelMeta>, crate::Error> {
    assert!(*project_id > 0);
    let rows: Vec<NotificationChannelMetaRow> = crate::schema::project_notification_channels::table
        .filter(crate::schema::project_notification_channels::project_id.eq(project_id))
        .filter(crate::schema::project_notification_channels::enabled.eq(true))
        .select(NotificationChannelMetaRow::as_select())
        .order(crate::schema::project_notification_channels::id.asc())
        .load_at_most(connection, CHANNELS_PER_PROJECT_MAX)
        .await?;
    assert!(rows.len() <= usize::from(CHANNELS_PER_PROJECT_MAX));
    assert!(rows.iter().all(|row| row.enabled));
    Ok(rows.into_iter().map(NotificationChannelMeta::from).collect())
}

pub async fn list_enabled_notification_channels_for_projects(
    connection: &mut crate::WriteConnection<'_>,
    project_ids: &[crate::types::ProjectId],
) -> Result<Vec<NotificationChannelMeta>, crate::Error> {
    if project_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(project_ids.iter().all(|project_id| **project_id > 0));
    let mut seen = std::collections::HashSet::with_capacity(project_ids.len());
    let unique_project_ids: Vec<crate::types::ProjectId> =
        project_ids.iter().copied().filter(|project_id| seen.insert(*project_id)).collect();
    assert!(
        unique_project_ids.len() <= usize::from(NOTIFICATION_BATCH_PROJECTS_MAX),
        "project_ids len {} exceeds NOTIFICATION_BATCH_PROJECTS_MAX \
         ({NOTIFICATION_BATCH_PROJECTS_MAX})",
        unique_project_ids.len()
    );
    let projects_count = u16::try_from(unique_project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by NOTIFICATION_BATCH_PROJECTS_MAX"));
    let channels_max = projects_count
        .checked_mul(CHANNELS_PER_PROJECT_MAX)
        .unwrap_or_else(|| unreachable!("NOTIFICATION_BATCH_PROJECTS_MAX * CHANNELS fits u16"));
    let rows: Vec<NotificationChannelMetaRow> = crate::schema::project_notification_channels::table
        .filter(
            crate::schema::project_notification_channels::project_id.eq_any(&unique_project_ids),
        )
        .filter(crate::schema::project_notification_channels::enabled.eq(true))
        .select(NotificationChannelMetaRow::as_select())
        .order((
            crate::schema::project_notification_channels::project_id.asc(),
            crate::schema::project_notification_channels::id.asc(),
        ))
        .load_at_most(connection, channels_max)
        .await?;
    assert!(rows.len() <= usize::from(channels_max));
    assert!(rows.iter().all(|row| row.enabled));
    Ok(rows.into_iter().map(NotificationChannelMeta::from).collect())
}

pub async fn get_stored_notification_channel(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    channel_id: crate::types::NotificationChannelId,
) -> Result<GetStoredNotificationChannelOutcome, crate::Error> {
    assert!(*project_id > 0);
    assert!(*channel_id > 0);
    let row: Option<StoredNotificationChannelRow> =
        crate::schema::project_notification_channels::table
            .filter(crate::schema::project_notification_channels::project_id.eq(project_id))
            .filter(crate::schema::project_notification_channels::id.eq(channel_id))
            .select(StoredNotificationChannelRow::as_select())
            .load_at_most_one(connection)
            .await?;
    match row {
        Some(row) => Ok(GetStoredNotificationChannelOutcome::Found(Box::new(row.into()))),
        None => Ok(GetStoredNotificationChannelOutcome::NotFound),
    }
}

pub async fn get_stored_notification_channel_by_id(
    connection: &mut crate::ReadConnection<'_>,
    channel_id: crate::types::NotificationChannelId,
) -> Result<GetStoredNotificationChannelOutcome, crate::Error> {
    assert!(*channel_id > 0);
    let row: Option<StoredNotificationChannelRow> =
        crate::schema::project_notification_channels::table
            .filter(crate::schema::project_notification_channels::id.eq(channel_id))
            .select(StoredNotificationChannelRow::as_select())
            .load_at_most_one(connection)
            .await?;
    match row {
        Some(row) => Ok(GetStoredNotificationChannelOutcome::Found(Box::new(row.into()))),
        None => Ok(GetStoredNotificationChannelOutcome::NotFound),
    }
}

pub async fn create_project_notification_channel(
    connection: &mut crate::WriteConnection<'_>,
    input: &CreateNotificationChannelInput,
) -> Result<CreateNotificationChannelOutcome, crate::Error> {
    assert!(*input.project_id > 0);
    assert!(input.notify_on_failure || input.notify_on_recovery || input.notify_on_fuzz_crash);
    let now = connection.now();
    let exists: Option<crate::types::ProjectId> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(input.project_id))
        .select(crate::schema::projects::id)
        .load_at_most_one(connection)
        .await?;
    if exists.is_none() {
        return Ok(CreateNotificationChannelOutcome::ProjectNotFound);
    }
    let existing_name: Option<crate::types::NotificationChannelId> =
        crate::schema::project_notification_channels::table
            .filter(crate::schema::project_notification_channels::project_id.eq(input.project_id))
            .filter(crate::schema::project_notification_channels::name.eq(&input.name))
            .select(crate::schema::project_notification_channels::id)
            .load_at_most_one(connection)
            .await?;
    if existing_name.is_some() {
        return Ok(CreateNotificationChannelOutcome::AlreadyExists);
    }
    let count: i64 = crate::schema::project_notification_channels::table
        .filter(crate::schema::project_notification_channels::project_id.eq(input.project_id))
        .count()
        .load_one(connection)
        .await?;
    if count >= i64::from(CHANNELS_PER_PROJECT_MAX) {
        return Ok(CreateNotificationChannelOutcome::LimitReached);
    }
    let trigger_events = dedup_trigger_events(&input.trigger_events);
    let (kind, target_ciphertext, telegram_chat_id, secret_ciphertext) = match &input.target {
        StoredChannelTarget::Telegram { bot_token, chat_id } => (
            crate::types::notifications::NotificationChannelKind::Telegram,
            bot_token,
            Some(chat_id),
            None,
        ),
        StoredChannelTarget::Webhook { url, signing_secret } => (
            crate::types::notifications::NotificationChannelKind::Webhook,
            url,
            None,
            signing_secret.as_ref(),
        ),
    };
    let created: Option<NotificationChannelMetaRow> =
        diesel::insert_into(crate::schema::project_notification_channels::table)
            .values((
                crate::schema::project_notification_channels::project_id.eq(input.project_id),
                crate::schema::project_notification_channels::name.eq(&input.name),
                crate::schema::project_notification_channels::kind.eq(kind),
                crate::schema::project_notification_channels::target_ciphertext
                    .eq(target_ciphertext),
                crate::schema::project_notification_channels::target_preview
                    .eq(&input.target_preview),
                crate::schema::project_notification_channels::telegram_chat_id.eq(telegram_chat_id),
                crate::schema::project_notification_channels::secret_ciphertext
                    .eq(secret_ciphertext),
                crate::schema::project_notification_channels::has_signing_secret
                    .eq(secret_ciphertext.is_some()),
                crate::schema::project_notification_channels::enabled.eq(input.enabled),
                crate::schema::project_notification_channels::notify_on_failure
                    .eq(input.notify_on_failure),
                crate::schema::project_notification_channels::notify_on_recovery
                    .eq(input.notify_on_recovery),
                crate::schema::project_notification_channels::notify_on_fuzz_crash
                    .eq(input.notify_on_fuzz_crash),
                crate::schema::project_notification_channels::branch_pattern
                    .eq(&input.branch_pattern),
                crate::schema::project_notification_channels::trigger_events.eq(&trigger_events),
                crate::schema::project_notification_channels::created_at.eq(now),
                crate::schema::project_notification_channels::updated_at.eq(now),
            ))
            .on_conflict((
                crate::schema::project_notification_channels::project_id,
                crate::schema::project_notification_channels::name,
            ))
            .do_nothing()
            .returning(NotificationChannelMetaRow::as_select())
            .get_at_most_one(connection)
            .await?;
    match created {
        Some(row) => Ok(CreateNotificationChannelOutcome::Created(row.into())),
        None => Ok(CreateNotificationChannelOutcome::AlreadyExists),
    }
}

pub async fn update_project_notification_channel(
    connection: &mut crate::WriteConnection<'_>,
    input: &UpdateNotificationChannelInput,
) -> Result<UpdateNotificationChannelOutcome, crate::Error> {
    assert!(*input.project_id > 0);
    assert!(*input.channel_id > 0);
    assert!(input.notify_on_failure || input.notify_on_recovery || input.notify_on_fuzz_crash);
    let existing: Option<StoredNotificationChannelRow> =
        crate::schema::project_notification_channels::table
            .filter(crate::schema::project_notification_channels::project_id.eq(input.project_id))
            .filter(crate::schema::project_notification_channels::id.eq(input.channel_id))
            .select(StoredNotificationChannelRow::as_select())
            .load_at_most_one(connection)
            .await?;
    let Some(existing) = existing else {
        return Ok(UpdateNotificationChannelOutcome::NotFound);
    };
    if existing.name != input.name {
        let conflict: Option<crate::types::NotificationChannelId> =
            crate::schema::project_notification_channels::table
                .filter(
                    crate::schema::project_notification_channels::project_id.eq(input.project_id),
                )
                .filter(crate::schema::project_notification_channels::name.eq(&input.name))
                .filter(crate::schema::project_notification_channels::id.ne(input.channel_id))
                .select(crate::schema::project_notification_channels::id)
                .load_at_most_one(connection)
                .await?;
        if conflict.is_some() {
            return Ok(UpdateNotificationChannelOutcome::AlreadyExists);
        }
    }
    let now = connection.now();
    let (target_ciphertext, target_preview, telegram_chat_id, secret_ciphertext) =
        match (&input.target, existing.kind) {
            (
                ChannelTargetUpdate::Telegram { bot_token, chat },
                crate::types::notifications::NotificationChannelKind::Telegram,
            ) => {
                let (chat_id, target_preview) = match chat {
                    Some(chat) => (Some(chat.chat_id.clone()), chat.target_preview.clone()),
                    None => (existing.telegram_chat_id, existing.target_preview),
                };
                let bot_token = bot_token.clone().unwrap_or(existing.target_ciphertext);
                (bot_token, target_preview, chat_id, None)
            },
            (
                ChannelTargetUpdate::Webhook { url, signing_secret },
                crate::types::notifications::NotificationChannelKind::Webhook,
            ) => {
                let (url, target_preview) = match url {
                    Some(update) => (update.url.clone(), update.target_preview.clone()),
                    None => (existing.target_ciphertext, existing.target_preview),
                };
                let signing_secret = match signing_secret {
                    SigningSecretUpdate::Keep => existing.secret_ciphertext,
                    SigningSecretUpdate::Clear => None,
                    SigningSecretUpdate::Replace(sealed) => Some(sealed.clone()),
                };
                (url, target_preview, None, signing_secret)
            },
            (ChannelTargetUpdate::Telegram { .. } | ChannelTargetUpdate::Webhook { .. }, kind) => {
                unreachable!("notification channel {} stays {kind:?}", *input.channel_id)
            },
        };
    let has_signing_secret = secret_ciphertext.is_some();
    let trigger_events = dedup_trigger_events(&input.trigger_events);
    let updated: Option<NotificationChannelMetaRow> = diesel::update(
        crate::schema::project_notification_channels::table
            .filter(crate::schema::project_notification_channels::project_id.eq(input.project_id))
            .filter(crate::schema::project_notification_channels::id.eq(input.channel_id)),
    )
    .set((
        crate::schema::project_notification_channels::name.eq(&input.name),
        crate::schema::project_notification_channels::target_ciphertext.eq(&target_ciphertext),
        crate::schema::project_notification_channels::target_preview.eq(&target_preview),
        crate::schema::project_notification_channels::telegram_chat_id.eq(&telegram_chat_id),
        crate::schema::project_notification_channels::secret_ciphertext.eq(&secret_ciphertext),
        crate::schema::project_notification_channels::has_signing_secret.eq(has_signing_secret),
        crate::schema::project_notification_channels::enabled.eq(input.enabled),
        crate::schema::project_notification_channels::notify_on_failure.eq(input.notify_on_failure),
        crate::schema::project_notification_channels::notify_on_recovery
            .eq(input.notify_on_recovery),
        crate::schema::project_notification_channels::notify_on_fuzz_crash
            .eq(input.notify_on_fuzz_crash),
        crate::schema::project_notification_channels::branch_pattern.eq(&input.branch_pattern),
        crate::schema::project_notification_channels::trigger_events.eq(&trigger_events),
        crate::schema::project_notification_channels::updated_at.eq(now),
    ))
    .returning(NotificationChannelMetaRow::as_select())
    .get_at_most_one(connection)
    .await?;
    match updated {
        Some(row) => Ok(UpdateNotificationChannelOutcome::Updated(row.into())),
        None => Ok(UpdateNotificationChannelOutcome::NotFound),
    }
}

pub async fn delete_project_notification_channel(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    channel_id: crate::types::NotificationChannelId,
) -> Result<DeleteNotificationChannelOutcome, crate::Error> {
    assert!(*project_id > 0);
    assert!(*channel_id > 0);
    let deleted = diesel::delete(
        crate::schema::project_notification_channels::table
            .filter(crate::schema::project_notification_channels::project_id.eq(project_id))
            .filter(crate::schema::project_notification_channels::id.eq(channel_id)),
    )
    .execute_at_most_one(connection)
    .await?;
    if deleted {
        Ok(DeleteNotificationChannelOutcome::Deleted)
    } else {
        Ok(DeleteNotificationChannelOutcome::NotFound)
    }
}

fn sanitize_delivery_error(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|ch| if ch.is_control() && ch != '\t' && ch != '\n' { ' ' } else { ch })
        .collect();
    crate::queries::cut(cleaned.trim(), crate::types::notifications::DELIVERY_ERROR_LEN_MAX)
}

pub async fn record_notification_delivery(
    connection: &mut crate::WriteConnection<'_>,
    channel_id: crate::types::NotificationChannelId,
    outcome: &DeliveryOutcome,
) -> Result<RecordNotificationDeliveryOutcome, crate::Error> {
    assert!(*channel_id > 0);
    let now = connection.now();
    let error_text = outcome.error().map(sanitize_delivery_error);
    let updated = diesel::update(
        crate::schema::project_notification_channels::table
            .filter(crate::schema::project_notification_channels::id.eq(channel_id)),
    )
    .set((
        crate::schema::project_notification_channels::last_delivery_at.eq(Some(now)),
        crate::schema::project_notification_channels::last_delivery_status
            .eq(Some(outcome.status())),
        crate::schema::project_notification_channels::last_delivery_http_status
            .eq(outcome.http_status()),
        crate::schema::project_notification_channels::last_delivery_error.eq(error_text),
    ))
    .execute_at_most_one(connection)
    .await?;
    if updated {
        Ok(RecordNotificationDeliveryOutcome::Recorded)
    } else {
        Ok(RecordNotificationDeliveryOutcome::NotFound)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunNotificationContext {
    pub run_id: crate::types::RunId,
    pub project_id: crate::types::ProjectId,
    pub project_slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub ref_name: crate::types::GitRefName,
    pub head_sha: crate::types::Commit,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub actor: crate::types::GithubActor,
    pub state: crate::types::RunState,
    pub failed_jobs: Vec<String>,
    pub crashed_jobs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RunNotificationContextOutcome {
    Found(Box<RunNotificationContext>),
    NotFound,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct RunContextRow {
    id: crate::types::RunId,
    project_id: crate::types::ProjectId,
    ref_name: crate::types::GitRefName,
    head_sha: crate::types::Commit,
    trigger_event: crate::types::RunTriggerEvent,
    actor: crate::types::GithubActor,
    state: crate::types::RunState,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct ProjectContextRow {
    slug: crate::types::ProjectSlug,
    github_owner: crate::types::GithubLogin,
    github_repo: crate::types::GithubRepoName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
struct JobNameStateRow {
    name: crate::types::JobName,
    state: crate::types::JobState,
}

pub const FLEET_ALERT_CHANNELS_MAX: u16 = 500;

const FLEET_ALERT_CHANNELS_MAX_NZ: std::num::NonZeroU16 =
    match std::num::NonZeroU16::new(FLEET_ALERT_CHANNELS_MAX) {
        Some(value) => value,
        None => unreachable!(),
    };

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(
    table_name = crate::schema::project_notification_channels,
    check_for_backend(diesel::pg::Pg)
)]
pub struct FleetAlertChannel {
    pub id: crate::types::NotificationChannelId,
    pub kind: crate::types::notifications::NotificationChannelKind,
    pub target_preview: crate::types::notifications::TargetPreview,
}

pub async fn list_enabled_fleet_alert_channels(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<FleetAlertChannel>, crate::Error> {
    crate::schema::project_notification_channels::table
        .inner_join(crate::schema::projects::table)
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(crate::schema::project_notification_channels::enabled.eq(true))
        .filter(crate::schema::project_notification_channels::notify_on_failure.eq(true))
        .order(crate::schema::project_notification_channels::id.asc())
        .select(FleetAlertChannel::as_select())
        .load_up_to(connection, FLEET_ALERT_CHANNELS_MAX_NZ)
        .await
}

pub async fn load_run_notification_context(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<RunNotificationContextOutcome, crate::Error> {
    assert!(*run_id > 0);
    let run: Option<RunContextRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunContextRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(run) = run else {
        return Ok(RunNotificationContextOutcome::NotFound);
    };
    let project: ProjectContextRow = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(run.project_id))
        .select(ProjectContextRow::as_select())
        .load_one(connection)
        .await?;
    let jobs: Vec<JobNameStateRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .filter(
            crate::schema::jobs::state
                .eq(crate::types::JobState::Failed)
                .or(crate::schema::jobs::state.eq(crate::types::JobState::TimedOut))
                .or(crate::schema::jobs::state.eq(crate::types::JobState::WorkerLost))
                .or(crate::schema::jobs::state.eq(crate::types::JobState::Crashed)),
        )
        .select(JobNameStateRow::as_select())
        .order(crate::schema::jobs::name.asc())
        .load_at_most(connection, crate::queries::ci_runs::RUN_JOBS_MAX)
        .await?;
    let mut failed_jobs = Vec::new();
    let mut crashed_jobs = Vec::new();
    for job in jobs {
        if job.state == crate::types::JobState::Crashed {
            crashed_jobs.push(job.name.as_str().to_owned());
        } else {
            failed_jobs.push(job.name.as_str().to_owned());
        }
    }
    Ok(RunNotificationContextOutcome::Found(Box::new(RunNotificationContext {
        run_id: run.id,
        project_id: run.project_id,
        project_slug: project.slug,
        github_owner: project.github_owner,
        github_repo: project.github_repo,
        ref_name: run.ref_name,
        head_sha: run.head_sha,
        trigger_event: run.trigger_event,
        actor: run.actor,
        state: run.state,
        failed_jobs,
        crashed_jobs,
    })))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunNotificationMeta {
    pub run_id: crate::types::RunId,
    pub project_id: crate::types::ProjectId,
    pub ref_name: crate::types::GitRefName,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub state: crate::types::RunState,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct RunNotificationMetaRow {
    id: crate::types::RunId,
    project_id: crate::types::ProjectId,
    ref_name: crate::types::GitRefName,
    trigger_event: crate::types::RunTriggerEvent,
    state: crate::types::RunState,
}

impl From<RunNotificationMetaRow> for RunNotificationMeta {
    fn from(row: RunNotificationMetaRow) -> Self {
        Self {
            run_id: row.id,
            project_id: row.project_id,
            ref_name: row.ref_name,
            trigger_event: row.trigger_event,
            state: row.state,
        }
    }
}

pub async fn load_run_notification_meta(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<RunNotificationMeta>, crate::Error> {
    assert!(*run_id > 0);
    let run: Option<RunNotificationMetaRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq(run_id))
        .select(RunNotificationMetaRow::as_select())
        .load_at_most_one(connection)
        .await?;
    if let Some(ref row) = run {
        assert_eq!(row.id, run_id);
    }
    Ok(run.map(RunNotificationMeta::from))
}

fn unique_bounded_run_ids(run_ids: &[crate::types::RunId]) -> Vec<crate::types::RunId> {
    assert!(run_ids.iter().all(|run_id| **run_id > 0));
    let mut seen = std::collections::HashSet::with_capacity(run_ids.len());
    let unique: Vec<crate::types::RunId> =
        run_ids.iter().copied().filter(|run_id| seen.insert(*run_id)).collect();
    assert!(
        unique.len() <= usize::from(NOTIFICATION_BATCH_RUNS_MAX),
        "run_ids len {} exceeds NOTIFICATION_BATCH_RUNS_MAX ({NOTIFICATION_BATCH_RUNS_MAX})",
        unique.len()
    );
    unique
}

pub async fn load_runs_notification_meta(
    connection: &mut crate::WriteConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<RunNotificationMeta>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(Vec::new());
    }
    let unique_run_ids = unique_bounded_run_ids(run_ids);
    let limit = u16::try_from(unique_run_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by NOTIFICATION_BATCH_RUNS_MAX"));
    let rows: Vec<RunNotificationMetaRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq_any(&unique_run_ids))
        .select(RunNotificationMetaRow::as_select())
        .load_at_most(connection, limit)
        .await?;
    assert!(rows.len() <= unique_run_ids.len());
    Ok(rows.into_iter().map(RunNotificationMeta::from).collect())
}

pub async fn run_has_crashed_job(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<bool, crate::Error> {
    assert!(*run_id > 0);
    let crashed: Vec<crate::types::JobId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Crashed))
        .select(crate::schema::jobs::id)
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    assert!(crashed.len() <= 1);
    Ok(!crashed.is_empty())
}

pub async fn load_crashed_job_run_ids(
    connection: &mut crate::WriteConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<crate::types::RunId>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(Vec::new());
    }
    let unique_run_ids = unique_bounded_run_ids(run_ids);
    let limit = u16::try_from(unique_run_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by NOTIFICATION_BATCH_RUNS_MAX"));
    let rows: Vec<crate::types::RunId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq_any(&unique_run_ids))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Crashed))
        .distinct_on(crate::schema::jobs::run_id)
        .order(crate::schema::jobs::run_id.asc())
        .select(crate::schema::jobs::run_id)
        .load_at_most(connection, limit)
        .await?;
    assert!(rows.len() <= unique_run_ids.len());
    Ok(rows)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcludedRunState {
    Succeeded,
    Failed,
}

impl ConcludedRunState {
    #[must_use]
    pub const fn into_run_state(self) -> crate::types::RunState {
        match self {
            Self::Succeeded => crate::types::RunState::Succeeded,
            Self::Failed => crate::types::RunState::Failed,
        }
    }

    fn from_run_state(state: crate::types::RunState) -> Self {
        match state {
            crate::types::RunState::Succeeded => Self::Succeeded,
            crate::types::RunState::Failed => Self::Failed,
            crate::types::RunState::Held
            | crate::types::RunState::Pending
            | crate::types::RunState::Waiting
            | crate::types::RunState::Running
            | crate::types::RunState::Cancelled => {
                unreachable!("previous concluded state query only selects Succeeded or Failed")
            },
        }
    }
}

pub async fn load_previous_concluded_state(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    ref_name: &crate::types::GitRefName,
    run_id: crate::types::RunId,
) -> Result<Option<ConcludedRunState>, crate::Error> {
    assert!(*project_id > 0);
    assert!(*run_id > 0);
    let state: Option<crate::types::RunState> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::runs::ref_name.eq(ref_name))
        .filter(crate::schema::runs::id.lt(run_id))
        .filter(
            crate::schema::runs::state
                .eq(crate::types::RunState::Succeeded)
                .or(crate::schema::runs::state.eq(crate::types::RunState::Failed)),
        )
        .select(crate::schema::runs::state)
        .order(crate::schema::runs::id.desc())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .pop();
    Ok(state.map(ConcludedRunState::from_run_state))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviousConcludedState {
    pub run_id: crate::types::RunId,
    pub previous_state: ConcludedRunState,
}

diesel::alias! {
    const PREVIOUS_RUNS: Alias<PreviousRunsAlias> = crate::schema::runs as previous_runs;
}

type PreviousRunField<Column> = diesel::query_source::AliasedField<PreviousRunsAlias, Column>;

type PreviousRunFilter = diesel::dsl::And<
    diesel::dsl::And<
        diesel::dsl::And<
            diesel::dsl::Eq<
                PreviousRunField<crate::schema::runs::project_id>,
                crate::schema::runs::project_id,
            >,
            diesel::dsl::Eq<
                PreviousRunField<crate::schema::runs::ref_name>,
                crate::schema::runs::ref_name,
            >,
        >,
        diesel::dsl::Lt<PreviousRunField<crate::schema::runs::id>, crate::schema::runs::id>,
    >,
    diesel::dsl::Or<
        diesel::dsl::Eq<PreviousRunField<crate::schema::runs::state>, crate::types::RunState>,
        diesel::dsl::Eq<PreviousRunField<crate::schema::runs::state>, crate::types::RunState>,
    >,
>;

type PreviousConcludedStateSubquery = diesel::dsl::SingleValue<
    diesel::dsl::Limit<
        diesel::dsl::Order<
            diesel::dsl::Select<
                diesel::dsl::Filter<
                    diesel::query_source::Alias<PreviousRunsAlias>,
                    PreviousRunFilter,
                >,
                PreviousRunField<crate::schema::runs::state>,
            >,
            diesel::dsl::Desc<PreviousRunField<crate::schema::runs::id>>,
        >,
    >,
>;

fn previous_concluded_state_subquery() -> PreviousConcludedStateSubquery {
    PREVIOUS_RUNS
        .filter(
            PREVIOUS_RUNS
                .field(crate::schema::runs::project_id)
                .eq(crate::schema::runs::project_id)
                .and(
                    PREVIOUS_RUNS
                        .field(crate::schema::runs::ref_name)
                        .eq(crate::schema::runs::ref_name),
                )
                .and(PREVIOUS_RUNS.field(crate::schema::runs::id).lt(crate::schema::runs::id))
                .and(
                    PREVIOUS_RUNS
                        .field(crate::schema::runs::state)
                        .eq(crate::types::RunState::Succeeded)
                        .or(PREVIOUS_RUNS
                            .field(crate::schema::runs::state)
                            .eq(crate::types::RunState::Failed)),
                ),
        )
        .select(PREVIOUS_RUNS.field(crate::schema::runs::state))
        .order(PREVIOUS_RUNS.field(crate::schema::runs::id).desc())
        .limit(1)
        .single_value()
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
struct PreviousConcludedRunRow {
    id: crate::types::RunId,
    #[diesel(select_expression = previous_concluded_state_subquery())]
    #[diesel(select_expression_type = PreviousConcludedStateSubquery)]
    previous_state: Option<crate::types::RunState>,
}

pub async fn load_previous_concluded_states(
    connection: &mut crate::WriteConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<PreviousConcludedState>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(Vec::new());
    }
    let unique_run_ids = unique_bounded_run_ids(run_ids);
    let limit = u16::try_from(unique_run_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by NOTIFICATION_BATCH_RUNS_MAX"));
    let rows: Vec<PreviousConcludedRunRow> = crate::schema::runs::table
        .filter(crate::schema::runs::id.eq_any(&unique_run_ids))
        .select(PreviousConcludedRunRow::as_select())
        .order(crate::schema::runs::id.asc())
        .load_at_most(connection, limit)
        .await?;
    assert!(rows.len() <= unique_run_ids.len());
    let results: Vec<PreviousConcludedState> = rows
        .into_iter()
        .filter_map(|row| {
            row.previous_state.map(|state| PreviousConcludedState {
                run_id: row.id,
                previous_state: ConcludedRunState::from_run_state(state),
            })
        })
        .collect();
    assert!(results.len() <= unique_run_ids.len());
    Ok(results)
}
