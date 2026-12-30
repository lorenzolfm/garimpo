use crate::Run as _;
use diesel::BoolExpressionMethods as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const DELIVERY_ID_BYTES_MAX: usize = 128;
pub const EVENT_NAME_BYTES_MAX: usize = 64;
pub const HOOK_CURSOR_BYTES_MAX: usize = 512;
pub const WEBHOOK_PAYLOAD_RETENTION_DAYS: i64 = 7;
pub const WEBHOOK_PAYLOAD_CAP_PER_SCOPE: i64 = 500;
pub const UNVERIFIED_DELIVERY_RETENTION_DAYS: i64 = 7;
pub const UNVERIFIED_PRUNE_BATCH_MAX: u16 = 5_000;
pub const RECORDED_LOOKUP_MAX: u16 = 1_000;
pub const DELIVERY_LIST_LIMIT_DEFAULT: u32 = 50;
pub const DELIVERY_LIST_LIMIT_MAX: u32 = 200;

const _: () = assert!(DELIVERY_ID_BYTES_MAX > 0);
const _: () = assert!(EVENT_NAME_BYTES_MAX > 0);
const _: () = assert!(HOOK_CURSOR_BYTES_MAX > 0);
const _: () = assert!(WEBHOOK_PAYLOAD_RETENTION_DAYS > 0);
const _: () = assert!(WEBHOOK_PAYLOAD_CAP_PER_SCOPE > 0);
const _: () = assert!(UNVERIFIED_DELIVERY_RETENTION_DAYS > 0);
const _: () = assert!(UNVERIFIED_PRUNE_BATCH_MAX > 0);
const _: () = assert!(DELIVERY_LIST_LIMIT_DEFAULT > 0);
const _: () = assert!(DELIVERY_LIST_LIMIT_DEFAULT <= DELIVERY_LIST_LIMIT_MAX);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum RecordDeliveryOutcome {
    Recorded,
    Duplicate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderTokenError {
    Empty,
    TooLong { bytes: usize, max: usize },
    InvalidCharacters,
}

impl std::fmt::Display for HeaderTokenError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("must not be empty"),
            Self::TooLong { bytes, max } => {
                write!(formatter, "{bytes} bytes exceeds maximum {max}")
            },
            Self::InvalidCharacters => {
                formatter.write_str("must contain only printable ASCII characters")
            },
        }
    }
}

impl std::error::Error for HeaderTokenError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntheticDeliveryKind {
    InvalidSignature,
    BadRequest,
    Duplicate,
    Replay,
}

impl SyntheticDeliveryKind {
    const fn id_prefix(self) -> &'static str {
        match self {
            Self::InvalidSignature => "invalid-sig",
            Self::BadRequest => "bad-req",
            Self::Duplicate => "dup",
            Self::Replay => "replay",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WebhookDeliveryId(crate::types::NonEmptyText);

impl WebhookDeliveryId {
    pub fn parse(raw: impl Into<String>) -> Result<Self, HeaderTokenError> {
        let text = parse_token(raw.into(), DELIVERY_ID_BYTES_MAX)?;
        Ok(Self(text))
    }

    #[must_use]
    pub fn synthetic(kind: SyntheticDeliveryKind, at: crate::TransactionAt) -> Self {
        let raw = format!("{}-{}", kind.id_prefix(), *crate::types::Uuidv7::new(at));
        Self::parse(raw)
            .unwrap_or_else(|_| unreachable!("synthetic delivery id is valid printable ASCII"))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookEventName(crate::types::NonEmptyText);

impl WebhookEventName {
    pub fn parse(raw: impl Into<String>) -> Result<Self, HeaderTokenError> {
        let text = parse_token(raw.into(), EVENT_NAME_BYTES_MAX)?;
        Ok(Self(text))
    }

    #[must_use]
    pub fn unknown() -> Self {
        Self::parse("unknown")
            .unwrap_or_else(|_| unreachable!("unknown event name is valid printable ASCII"))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn parse_token(raw: String, max: usize) -> Result<crate::types::NonEmptyText, HeaderTokenError> {
    if raw.is_empty() {
        return Err(HeaderTokenError::Empty);
    }
    if raw.len() > max {
        return Err(HeaderTokenError::TooLong { bytes: raw.len(), max });
    }
    if !raw.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(HeaderTokenError::InvalidCharacters);
    }
    let text = crate::types::NonEmptyText::try_from(raw)
        .unwrap_or_else(|_| unreachable!("validated printable ASCII token is non-empty text"));
    Ok(text)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookRecoveryCursor(crate::types::NonEmptyText);

impl WebhookRecoveryCursor {
    pub fn parse(raw: impl Into<String>) -> Result<Self, HeaderTokenError> {
        let raw = raw.into();
        if raw.is_empty() {
            return Err(HeaderTokenError::Empty);
        }
        if raw.len() > HOOK_CURSOR_BYTES_MAX {
            return Err(HeaderTokenError::TooLong { bytes: raw.len(), max: HOOK_CURSOR_BYTES_MAX });
        }
        let valid = raw.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'%' | b'=')
        });
        if !valid {
            return Err(HeaderTokenError::InvalidCharacters);
        }
        let text = crate::types::NonEmptyText::try_from(raw)
            .unwrap_or_else(|_| unreachable!("validated recovery cursor is non-empty text"));
        Ok(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TruncatedRecoveryScan {
    pub cursor: WebhookRecoveryCursor,
    pub since: time::OffsetDateTime,
    pub recorded_at: time::OffsetDateTime,
    pub settled_until: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookRecoveryState {
    pub settled_until: Option<time::OffsetDateTime>,
    pub truncated: Option<TruncatedRecoveryScan>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebhookDeliveryMetadata {
    pub project_id: Option<crate::types::ProjectId>,
    pub github_repo_id: Option<crate::types::PositiveBigint>,
    pub action: Option<String>,
    pub ref_name: Option<String>,
    pub head_sha: Option<String>,
    pub actor: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WebhookDeliveryOutcomeRecord<'a> {
    pub status: crate::types::WebhookDeliveryStatus,
    pub reason: Option<&'a str>,
    pub http_status: i16,
    pub metadata: WebhookDeliveryMetadata,
    pub run_id: Option<crate::types::RunId>,
    pub deduplicated_run_id: Option<crate::types::RunId>,
    pub job_id: Option<crate::types::JobId>,
    pub payload: Option<&'a [u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookDeliveryScope {
    Project(crate::types::ProjectId),
    Unmatched,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookDeliveryFilter {
    pub scope: WebhookDeliveryScope,
    pub status: Option<crate::types::WebhookDeliveryStatus>,
    pub event_name: Option<WebhookEventName>,
    pub limit: u32,
    pub before_delivery_id: Option<WebhookDeliveryId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookDeliverySummary {
    pub delivery_id: WebhookDeliveryId,
    pub event_name: WebhookEventName,
    pub received_at: time::OffsetDateTime,
    pub status: Option<crate::types::WebhookDeliveryStatus>,
    pub reason: Option<String>,
    pub http_status: Option<i16>,
    pub project_id: Option<crate::types::ProjectId>,
    pub github_repo_id: Option<crate::types::PositiveBigint>,
    pub action: Option<String>,
    pub ref_name: Option<String>,
    pub head_sha: Option<String>,
    pub actor: Option<String>,
    pub run_id: Option<crate::types::RunId>,
    pub deduplicated_run_id: Option<crate::types::RunId>,
    pub job_id: Option<crate::types::JobId>,
    pub replayed_from_delivery_id: Option<WebhookDeliveryId>,
    pub payload_available: bool,
    pub payload_expired: bool,
    pub payload_bytes: Option<i32>,
    pub payload_expires_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookDeliveryDetail {
    pub summary: WebhookDeliverySummary,
    pub payload: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookDeliveryPage {
    pub deliveries: Vec<WebhookDeliverySummary>,
    pub next_before_delivery_id: Option<WebhookDeliveryId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ListDeliveriesOutcome {
    Listed(WebhookDeliveryPage),
    CursorNotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrunePayloadsSummary {
    pub pruned_count: u64,
    pub reclaimed_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestHead {
    pub head_sha: String,
    pub received_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
)]
struct DeliveryIdRow {
    delivery_id: crate::types::NonEmptyText,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
)]
struct DeliveryCursorRow {
    received_at: time::OffsetDateTime,
    delivery_id: crate::types::NonEmptyText,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
)]
struct DeliverySummaryRow {
    delivery_id: crate::types::NonEmptyText,
    event_name: crate::types::NonEmptyText,
    received_at: time::OffsetDateTime,
    deduplicated_run_id: Option<crate::types::RunId>,
    status: Option<crate::types::WebhookDeliveryStatus>,
    reason: Option<String>,
    http_status: Option<i16>,
    project_id: Option<crate::types::ProjectId>,
    github_repo_id: Option<crate::types::PositiveBigint>,
    action: Option<String>,
    ref_name: Option<String>,
    head_sha: Option<String>,
    actor: Option<String>,
    run_id: Option<crate::types::RunId>,
    job_id: Option<crate::types::JobId>,
    replayed_from_delivery_id: Option<crate::types::NonEmptyText>,
    payload_bytes: Option<i32>,
    payload_expires_at: Option<time::OffsetDateTime>,
    payload_pruned_at: Option<time::OffsetDateTime>,
}

impl From<DeliverySummaryRow> for WebhookDeliverySummary {
    fn from(row: DeliverySummaryRow) -> Self {
        let payload_expired = row.payload_pruned_at.is_some();
        let payload_available = row.payload_bytes.is_some() && !payload_expired;
        Self {
            delivery_id: WebhookDeliveryId(row.delivery_id),
            event_name: WebhookEventName(row.event_name),
            received_at: row.received_at,
            status: row.status,
            reason: row.reason,
            http_status: row.http_status,
            project_id: row.project_id,
            github_repo_id: row.github_repo_id,
            action: row.action,
            ref_name: row.ref_name,
            head_sha: row.head_sha,
            actor: row.actor,
            run_id: row.run_id,
            deduplicated_run_id: row.deduplicated_run_id,
            job_id: row.job_id,
            replayed_from_delivery_id: row.replayed_from_delivery_id.map(WebhookDeliveryId),
            payload_available,
            payload_expired,
            payload_bytes: row.payload_bytes,
            payload_expires_at: row.payload_expires_at,
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
)]
struct DeliveryDetailRow {
    #[diesel(embed)]
    summary: DeliverySummaryRow,
    payload: Option<Vec<u8>>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
)]
struct PayloadBytesRow {
    payload_bytes: Option<i32>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
)]
struct DeliveryHeadRow {
    head_sha: Option<String>,
    received_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
)]
struct DeliveryProjectScopeRow {
    project_id: Option<crate::types::ProjectId>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
)]
struct DeliveryReceivedAtRow {
    received_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_recovery_state,
)]
struct RecoveryStateRow {
    settled_until: Option<time::OffsetDateTime>,
    truncated_cursor: Option<crate::types::NonEmptyText>,
    truncated_since: Option<time::OffsetDateTime>,
    truncated_recorded_at: Option<time::OffsetDateTime>,
    truncated_settled_until: Option<time::OffsetDateTime>,
}

const PRUNE_BATCH_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(1_000).unwrap();
const PRUNE_SCOPES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(500).unwrap();

fn payload_fields(
    now: time::OffsetDateTime,
    payload: Option<&[u8]>,
) -> (Option<&[u8]>, Option<i32>, Option<time::OffsetDateTime>) {
    match payload {
        Some(bytes) => {
            let byte_len = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
            let expires_at = now + time::Duration::days(WEBHOOK_PAYLOAD_RETENTION_DAYS);
            (Some(bytes), Some(byte_len), Some(expires_at))
        },
        None => (None, None, None),
    }
}

pub async fn record_delivery(
    connection: &mut crate::WriteConnection<'_>,
    delivery_id: &WebhookDeliveryId,
    event_name: &WebhookEventName,
) -> Result<RecordDeliveryOutcome, crate::Error> {
    let now = connection.now().get();
    record_delivery_received_at(connection, delivery_id, event_name, now).await
}

pub async fn record_missed_delivery(
    connection: &mut crate::WriteConnection<'_>,
    delivery_id: &WebhookDeliveryId,
    event_name: &WebhookEventName,
    delivered_at: time::OffsetDateTime,
) -> Result<RecordDeliveryOutcome, crate::Error> {
    let received_at = delivered_at.min(connection.now().get());
    record_delivery_received_at(connection, delivery_id, event_name, received_at).await
}

async fn record_delivery_received_at(
    connection: &mut crate::WriteConnection<'_>,
    delivery_id: &WebhookDeliveryId,
    event_name: &WebhookEventName,
    received_at: time::OffsetDateTime,
) -> Result<RecordDeliveryOutcome, crate::Error> {
    let inserted: Option<DeliveryIdRow> =
        diesel::insert_into(crate::schema::github_webhook_deliveries::table)
            .values((
                crate::schema::github_webhook_deliveries::delivery_id.eq(&delivery_id.0),
                crate::schema::github_webhook_deliveries::event_name.eq(&event_name.0),
                crate::schema::github_webhook_deliveries::received_at.eq(received_at),
            ))
            .on_conflict(crate::schema::github_webhook_deliveries::delivery_id)
            .do_nothing()
            .returning(DeliveryIdRow::as_select())
            .get_at_most_one(connection)
            .await?;
    Ok(match inserted {
        Some(row) => {
            assert_eq!(&*row.delivery_id, delivery_id.as_str());
            RecordDeliveryOutcome::Recorded
        },
        None => RecordDeliveryOutcome::Duplicate,
    })
}

pub async fn record_replay_delivery(
    connection: &mut crate::WriteConnection<'_>,
    delivery_id: &WebhookDeliveryId,
    event_name: &WebhookEventName,
    replayed_from_delivery_id: &WebhookDeliveryId,
) -> Result<(), crate::Error> {
    let now = connection.now();
    diesel::insert_into(crate::schema::github_webhook_deliveries::table)
        .values((
            crate::schema::github_webhook_deliveries::delivery_id.eq(&delivery_id.0),
            crate::schema::github_webhook_deliveries::event_name.eq(&event_name.0),
            crate::schema::github_webhook_deliveries::received_at.eq(now),
            crate::schema::github_webhook_deliveries::replayed_from_delivery_id
                .eq(Some(&replayed_from_delivery_id.0)),
        ))
        .execute_exact(connection, 1)
        .await
}

type OutcomeColumns<'a> = (
    diesel::dsl::Eq<
        crate::schema::github_webhook_deliveries::status,
        Option<crate::types::WebhookDeliveryStatus>,
    >,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::reason, Option<&'a str>>,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::http_status, Option<i16>>,
    diesel::dsl::Eq<
        crate::schema::github_webhook_deliveries::project_id,
        Option<crate::types::ProjectId>,
    >,
    diesel::dsl::Eq<
        crate::schema::github_webhook_deliveries::github_repo_id,
        Option<crate::types::PositiveBigint>,
    >,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::action, Option<&'a str>>,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::ref_name, Option<&'a str>>,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::head_sha, Option<&'a str>>,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::actor, Option<&'a str>>,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::run_id, Option<crate::types::RunId>>,
    diesel::dsl::Eq<
        crate::schema::github_webhook_deliveries::deduplicated_run_id,
        Option<crate::types::RunId>,
    >,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::job_id, Option<crate::types::JobId>>,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::payload, Option<&'a [u8]>>,
    diesel::dsl::Eq<crate::schema::github_webhook_deliveries::payload_bytes, Option<i32>>,
    diesel::dsl::Eq<
        crate::schema::github_webhook_deliveries::payload_expires_at,
        Option<time::OffsetDateTime>,
    >,
);

fn outcome_columns<'a>(
    now: crate::TransactionAt,
    record: &'a WebhookDeliveryOutcomeRecord<'a>,
) -> OutcomeColumns<'a> {
    let (payload, payload_bytes, payload_expires_at) = payload_fields(now.get(), record.payload);
    (
        crate::schema::github_webhook_deliveries::status.eq(Some(record.status)),
        crate::schema::github_webhook_deliveries::reason.eq(record.reason),
        crate::schema::github_webhook_deliveries::http_status.eq(Some(record.http_status)),
        crate::schema::github_webhook_deliveries::project_id.eq(record.metadata.project_id),
        crate::schema::github_webhook_deliveries::github_repo_id.eq(record.metadata.github_repo_id),
        crate::schema::github_webhook_deliveries::action.eq(record.metadata.action.as_deref()),
        crate::schema::github_webhook_deliveries::ref_name.eq(record.metadata.ref_name.as_deref()),
        crate::schema::github_webhook_deliveries::head_sha.eq(record.metadata.head_sha.as_deref()),
        crate::schema::github_webhook_deliveries::actor.eq(record.metadata.actor.as_deref()),
        crate::schema::github_webhook_deliveries::run_id.eq(record.run_id),
        crate::schema::github_webhook_deliveries::deduplicated_run_id
            .eq(record.deduplicated_run_id),
        crate::schema::github_webhook_deliveries::job_id.eq(record.job_id),
        crate::schema::github_webhook_deliveries::payload.eq(payload),
        crate::schema::github_webhook_deliveries::payload_bytes.eq(payload_bytes),
        crate::schema::github_webhook_deliveries::payload_expires_at.eq(payload_expires_at),
    )
}

type NewestDeliveryOrder = (
    diesel::dsl::Desc<crate::schema::github_webhook_deliveries::received_at>,
    diesel::dsl::Desc<crate::schema::github_webhook_deliveries::delivery_id>,
);

fn newest_delivery_order() -> NewestDeliveryOrder {
    (
        crate::schema::github_webhook_deliveries::received_at.desc(),
        crate::schema::github_webhook_deliveries::delivery_id.desc(),
    )
}

fn filter_by_project_scope<ST>(
    query: crate::schema::github_webhook_deliveries::BoxedQuery<'_, diesel::pg::Pg, ST>,
    scope: WebhookDeliveryScope,
) -> crate::schema::github_webhook_deliveries::BoxedQuery<'_, diesel::pg::Pg, ST> {
    match scope {
        WebhookDeliveryScope::Project(project_id) => {
            query.filter(crate::schema::github_webhook_deliveries::project_id.eq(Some(project_id)))
        },
        WebhookDeliveryScope::Unmatched => {
            query.filter(crate::schema::github_webhook_deliveries::project_id.is_null())
        },
    }
}

pub async fn update_delivery_outcome(
    connection: &mut crate::WriteConnection<'_>,
    delivery_id: &WebhookDeliveryId,
    record: &WebhookDeliveryOutcomeRecord<'_>,
) -> Result<WebhookDeliverySummary, crate::Error> {
    let now = connection.now();
    let row: DeliverySummaryRow =
        diesel::update(crate::schema::github_webhook_deliveries::table.find(&delivery_id.0))
            .set(outcome_columns(now, record))
            .returning(DeliverySummaryRow::as_select())
            .get_one(connection)
            .await?;
    Ok(WebhookDeliverySummary::from(row))
}

pub async fn record_synthetic_delivery(
    connection: &mut crate::WriteConnection<'_>,
    kind: SyntheticDeliveryKind,
    event_name: &WebhookEventName,
    record: &WebhookDeliveryOutcomeRecord<'_>,
) -> Result<(), crate::Error> {
    let now = connection.now();
    let delivery_id = WebhookDeliveryId::synthetic(kind, now);
    let inserted: DeliveryIdRow =
        diesel::insert_into(crate::schema::github_webhook_deliveries::table)
            .values((
                crate::schema::github_webhook_deliveries::delivery_id.eq(&delivery_id.0),
                crate::schema::github_webhook_deliveries::event_name.eq(&event_name.0),
                crate::schema::github_webhook_deliveries::received_at.eq(now),
                outcome_columns(now, record),
            ))
            .returning(DeliveryIdRow::as_select())
            .get_one(connection)
            .await?;
    assert_eq!(inserted.delivery_id, delivery_id.0);
    Ok(())
}

pub async fn get_delivery(
    connection: &mut crate::ReadConnection<'_>,
    delivery_id: &WebhookDeliveryId,
) -> Result<Option<WebhookDeliveryDetail>, crate::Error> {
    let row: Option<DeliveryDetailRow> = crate::schema::github_webhook_deliveries::table
        .find(&delivery_id.0)
        .select(DeliveryDetailRow::as_select())
        .load_at_most_one(connection)
        .await?;
    Ok(row.map(|detail| WebhookDeliveryDetail {
        summary: WebhookDeliverySummary::from(detail.summary),
        payload: detail.payload,
    }))
}

pub async fn get_delivery_summary(
    connection: &mut crate::ReadConnection<'_>,
    delivery_id: &WebhookDeliveryId,
) -> Result<Option<WebhookDeliverySummary>, crate::Error> {
    let row: Option<DeliverySummaryRow> = crate::schema::github_webhook_deliveries::table
        .find(&delivery_id.0)
        .select(DeliverySummaryRow::as_select())
        .load_at_most_one(connection)
        .await?;
    Ok(row.map(WebhookDeliverySummary::from))
}

pub async fn recorded_among(
    connection: &mut crate::ReadConnection<'_>,
    delivery_ids: &[WebhookDeliveryId],
) -> Result<std::collections::BTreeSet<WebhookDeliveryId>, crate::Error> {
    assert!(delivery_ids.len() <= usize::from(RECORDED_LOOKUP_MAX));
    let keys: Vec<_> = delivery_ids.iter().map(|id| &id.0).collect();
    let recorded: Vec<DeliveryIdRow> = crate::schema::github_webhook_deliveries::table
        .select(DeliveryIdRow::as_select())
        .filter(crate::schema::github_webhook_deliveries::delivery_id.eq_any(keys))
        .load_at_most(connection, RECORDED_LOOKUP_MAX)
        .await?;
    Ok(recorded.into_iter().map(|row| WebhookDeliveryId(row.delivery_id)).collect())
}

pub async fn latest_head_after(
    connection: &mut crate::ReadConnection<'_>,
    github_repo_id: crate::types::PositiveBigint,
    ref_name: &str,
    after: time::OffsetDateTime,
) -> Result<Option<LatestHead>, crate::Error> {
    let latest: Vec<DeliveryHeadRow> = crate::schema::github_webhook_deliveries::table
        .select(DeliveryHeadRow::as_select())
        .filter(crate::schema::github_webhook_deliveries::received_at.gt(after))
        .filter(crate::schema::github_webhook_deliveries::github_repo_id.eq(Some(github_repo_id)))
        .filter(crate::schema::github_webhook_deliveries::ref_name.eq(Some(ref_name)))
        .filter(crate::schema::github_webhook_deliveries::head_sha.is_not_null())
        .filter(crate::schema::github_webhook_deliveries::replayed_from_delivery_id.is_null())
        .filter(
            crate::schema::github_webhook_deliveries::status
                .ne(Some(crate::types::WebhookDeliveryStatus::Duplicate)),
        )
        .order(newest_delivery_order())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    Ok(latest.into_iter().next().and_then(|row| {
        row.head_sha.map(|head_sha| LatestHead { head_sha, received_at: row.received_at })
    }))
}

pub async fn list_deliveries(
    connection: &mut crate::ReadConnection<'_>,
    filter: &WebhookDeliveryFilter,
) -> Result<ListDeliveriesOutcome, crate::Error> {
    let page_max = u16::try_from(filter.limit.clamp(1, DELIVERY_LIST_LIMIT_MAX))
        .ok()
        .and_then(std::num::NonZeroU16::new)
        .unwrap_or_else(|| unreachable!("a page holds 1 to {DELIVERY_LIST_LIMIT_MAX} deliveries"));

    let cursor: Option<DeliveryCursorRow> = match &filter.before_delivery_id {
        Some(before_id) => {
            let found = crate::schema::github_webhook_deliveries::table
                .find(&before_id.0)
                .select(DeliveryCursorRow::as_select())
                .load_at_most_one(connection)
                .await?;
            if found.is_none() {
                return Ok(ListDeliveriesOutcome::CursorNotFound);
            }
            found
        },
        None => None,
    };

    let mut query = filter_by_project_scope(
        crate::schema::github_webhook_deliveries::table
            .select(DeliverySummaryRow::as_select())
            .into_boxed(),
        filter.scope,
    );

    if let Some(status) = filter.status {
        query = query.filter(crate::schema::github_webhook_deliveries::status.eq(Some(status)));
    }
    if let Some(ref event_name) = filter.event_name {
        query =
            query.filter(crate::schema::github_webhook_deliveries::event_name.eq(&event_name.0));
    }
    if let Some(cursor_row) = cursor {
        query = query.filter(
            crate::schema::github_webhook_deliveries::received_at.lt(cursor_row.received_at).or(
                crate::schema::github_webhook_deliveries::received_at
                    .eq(cursor_row.received_at)
                    .and(
                        crate::schema::github_webhook_deliveries::delivery_id
                            .lt(cursor_row.delivery_id),
                    ),
            ),
        );
    }

    let page: crate::Page<DeliverySummaryRow> =
        query.order(newest_delivery_order()).load_page(connection, page_max).await?;
    let next_before_delivery_id =
        page.more_after().map(|last| WebhookDeliveryId(last.delivery_id.clone()));
    let deliveries: Vec<WebhookDeliverySummary> =
        page.into_rows().into_iter().map(WebhookDeliverySummary::from).collect();

    Ok(ListDeliveriesOutcome::Listed(WebhookDeliveryPage { deliveries, next_before_delivery_id }))
}

async fn prune_delivery_ids(
    connection: &mut crate::WriteConnection<'_>,
    now: time::OffsetDateTime,
    ids: &[crate::types::NonEmptyText],
) -> Result<PrunePayloadsSummary, crate::Error> {
    if ids.is_empty() {
        return Ok(PrunePayloadsSummary { pruned_count: 0, reclaimed_bytes: 0 });
    }
    let max_rows = u16::try_from(ids.len()).unwrap_or(u16::MAX);
    let pruned: Vec<PayloadBytesRow> = diesel::update(
        crate::schema::github_webhook_deliveries::table.filter(
            crate::schema::github_webhook_deliveries::delivery_id
                .eq_any(ids)
                .and(crate::schema::github_webhook_deliveries::payload.is_not_null()),
        ),
    )
    .set((
        crate::schema::github_webhook_deliveries::payload.eq(None::<Vec<u8>>),
        crate::schema::github_webhook_deliveries::payload_pruned_at.eq(Some(now)),
    ))
    .returning(PayloadBytesRow::as_select())
    .get_at_most(connection, max_rows)
    .await?;
    let pruned_count = u64::try_from(pruned.len()).unwrap_or(0);
    let reclaimed_bytes = pruned
        .iter()
        .filter_map(|row| row.payload_bytes)
        .filter_map(|bytes| u64::try_from(bytes).ok())
        .sum();
    Ok(PrunePayloadsSummary { pruned_count, reclaimed_bytes })
}

pub async fn prune_expired_payloads(
    connection: &mut crate::WriteConnection<'_>,
    per_scope_cap: i64,
) -> Result<PrunePayloadsSummary, crate::Error> {
    assert!(per_scope_cap > 0);
    let now = connection.now().get();

    let expired_ids: Vec<DeliveryIdRow> = crate::schema::github_webhook_deliveries::table
        .select(DeliveryIdRow::as_select())
        .filter(
            crate::schema::github_webhook_deliveries::payload
                .is_not_null()
                .and(crate::schema::github_webhook_deliveries::payload_expires_at.le(now)),
        )
        .order((
            crate::schema::github_webhook_deliveries::payload_expires_at.asc(),
            crate::schema::github_webhook_deliveries::delivery_id.asc(),
        ))
        .load_up_to(connection, PRUNE_BATCH_MAX)
        .await?;
    let expired_keys: Vec<_> = expired_ids.into_iter().map(|row| row.delivery_id).collect();
    let mut total = prune_delivery_ids(connection, now, &expired_keys).await?;

    let scopes: Vec<DeliveryProjectScopeRow> = crate::schema::github_webhook_deliveries::table
        .select(DeliveryProjectScopeRow::as_select())
        .filter(crate::schema::github_webhook_deliveries::payload.is_not_null())
        .distinct()
        .load_up_to(connection, PRUNE_SCOPES_MAX)
        .await?;

    for scope in scopes {
        let project_scope =
            scope.project_id.map_or(WebhookDeliveryScope::Unmatched, WebhookDeliveryScope::Project);
        let excess_rows: Vec<DeliveryIdRow> = filter_by_project_scope(
            crate::schema::github_webhook_deliveries::table
                .select(DeliveryIdRow::as_select())
                .filter(crate::schema::github_webhook_deliveries::payload.is_not_null())
                .into_boxed(),
            project_scope,
        )
        .order(newest_delivery_order())
        .offset(per_scope_cap)
        .load_up_to(connection, PRUNE_BATCH_MAX)
        .await?;
        if !excess_rows.is_empty() {
            let excess_keys: Vec<_> = excess_rows.into_iter().map(|row| row.delivery_id).collect();
            let batch = prune_delivery_ids(connection, now, &excess_keys).await?;
            total.pruned_count = total.pruned_count.saturating_add(batch.pruned_count);
            total.reclaimed_bytes = total.reclaimed_bytes.saturating_add(batch.reclaimed_bytes);
        }
    }

    Ok(total)
}

pub async fn delete_stale_unverified_deliveries(
    connection: &mut crate::WriteConnection<'_>,
) -> Result<usize, crate::Error> {
    let cutoff = connection.now().get() - time::Duration::days(UNVERIFIED_DELIVERY_RETENTION_DAYS);
    let stale: Vec<DeliveryIdRow> = crate::schema::github_webhook_deliveries::table
        .select(DeliveryIdRow::as_select())
        .filter(crate::schema::github_webhook_deliveries::project_id.is_null())
        .filter(crate::schema::github_webhook_deliveries::received_at.le(cutoff))
        .filter(crate::schema::github_webhook_deliveries::payload_bytes.is_null())
        .filter(crate::schema::github_webhook_deliveries::status.eq_any([
            crate::types::WebhookDeliveryStatus::InvalidSignature,
            crate::types::WebhookDeliveryStatus::BadRequest,
        ]))
        .order((
            crate::schema::github_webhook_deliveries::received_at.asc(),
            crate::schema::github_webhook_deliveries::delivery_id.asc(),
        ))
        .limit(i64::from(UNVERIFIED_PRUNE_BATCH_MAX))
        .load_at_most(connection, UNVERIFIED_PRUNE_BATCH_MAX)
        .await?;
    if stale.is_empty() {
        return Ok(0);
    }
    let keys: Vec<_> = stale.into_iter().map(|row| row.delivery_id).collect();
    diesel::delete(
        crate::schema::github_webhook_deliveries::table
            .filter(crate::schema::github_webhook_deliveries::delivery_id.eq_any(&keys)),
    )
    .execute_at_most(connection, keys.len())
    .await
}

pub async fn latest_received_at(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Option<time::OffsetDateTime>, crate::Error> {
    let rows: Vec<DeliveryReceivedAtRow> = crate::schema::github_webhook_deliveries::table
        .select(DeliveryReceivedAtRow::as_select())
        .order(newest_delivery_order())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    Ok(rows.into_iter().next().map(|row| row.received_at))
}

pub async fn load_recovery_state(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Option<WebhookRecoveryState>, crate::Error> {
    let row: Option<RecoveryStateRow> = crate::schema::github_webhook_recovery_state::table
        .find(crate::types::Tautology)
        .select(RecoveryStateRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let truncated = match (
        row.truncated_cursor,
        row.truncated_since,
        row.truncated_recorded_at,
        row.truncated_settled_until,
    ) {
        (None, None, None, None) => None,
        (Some(cursor), Some(since), Some(recorded_at), Some(settled_until)) => {
            Some(TruncatedRecoveryScan {
                cursor: WebhookRecoveryCursor(cursor),
                since,
                recorded_at,
                settled_until,
            })
        },
        _ => {
            return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                "inconsistent github_webhook_recovery_state truncation fields".into(),
            )));
        },
    };
    Ok(Some(WebhookRecoveryState { settled_until: row.settled_until, truncated }))
}

pub async fn save_recovery_state(
    connection: &mut crate::WriteConnection<'_>,
    state: &WebhookRecoveryState,
) -> Result<(), crate::Error> {
    let now = connection.now();
    let (cursor, since, recorded_at, truncated_settled_until) = match &state.truncated {
        Some(truncated) => (
            Some(&truncated.cursor.0),
            Some(truncated.since),
            Some(truncated.recorded_at),
            Some(truncated.settled_until),
        ),
        None => (None, None, None, None),
    };
    diesel::insert_into(crate::schema::github_webhook_recovery_state::table)
        .values((
            crate::schema::github_webhook_recovery_state::id.eq(crate::types::Tautology),
            crate::schema::github_webhook_recovery_state::settled_until.eq(state.settled_until),
            crate::schema::github_webhook_recovery_state::truncated_cursor.eq(cursor),
            crate::schema::github_webhook_recovery_state::truncated_since.eq(since),
            crate::schema::github_webhook_recovery_state::truncated_recorded_at.eq(recorded_at),
            crate::schema::github_webhook_recovery_state::truncated_settled_until
                .eq(truncated_settled_until),
            crate::schema::github_webhook_recovery_state::updated_at.eq(now),
        ))
        .on_conflict(crate::schema::github_webhook_recovery_state::id)
        .do_update()
        .set((
            crate::schema::github_webhook_recovery_state::settled_until.eq(state.settled_until),
            crate::schema::github_webhook_recovery_state::truncated_cursor.eq(cursor),
            crate::schema::github_webhook_recovery_state::truncated_since.eq(since),
            crate::schema::github_webhook_recovery_state::truncated_recorded_at.eq(recorded_at),
            crate::schema::github_webhook_recovery_state::truncated_settled_until
                .eq(truncated_settled_until),
            crate::schema::github_webhook_recovery_state::updated_at.eq(now),
        ))
        .execute_exact(connection, 1)
        .await
}

#[cfg(test)]
mod tests {
    struct Fixture {
        _test_database: crate::testing::TestDatabase,
        pool: crate::Pool,
        client: tokio_postgres::Client,
        project_id: crate::types::ProjectId,
        run_id: crate::types::RunId,
        job_id: crate::types::JobId,
    }

    async fn setup() -> Fixture {
        let test_database = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_database.url(),
            std::num::NonZeroU16::new(2).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);

        let project_row: i64 = client
            .query_one(
                "INSERT INTO projects (
                   public_id, slug, github_owner, github_repo, default_branch, visibility,
                   trusted_authors_only, trusted_authors, allow_forks, default_labels, enabled,
                   created_at, updated_at
                 ) VALUES (
                   uuidv7(), 'elo'::ci_slug, 'acme', 'elo'::github_repo_name, 'main',
                   'private', FALSE, '{}', FALSE, '{}', TRUE, now(), now()
                 ) RETURNING id",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        let run_row: i64 = client
            .query_one(
                "INSERT INTO runs (
                   public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
                   pr_sender_is_bot, actor, state, cancel_reason, version,
                   created_at, started_at, finished_at, updated_at, state_since
                 ) VALUES (
                   uuidv7(), $1, 'push'::run_trigger_event, 'refs/heads/main', repeat('a', 40),
                   NULL, NULL, NULL, 'octocat', 'running'::run_state, NULL, 1,
                   now(), now(), NULL, now(), now()
                 ) RETURNING id",
                &[&project_row],
            )
            .await
            .unwrap()
            .get(0);
        let job_row: i64 = client
            .query_one(
                "INSERT INTO jobs (
                   public_id, run_id, name, kind, depends_on, required_arch, required_labels,
                   spec_json, state, attempt, max_attempts, worker_id, lease_id, lease_expires_at,
                   network_failure, summary_markdown, summary_json, created_at, started_at,
                   finished_at, updated_at
                 ) VALUES (
                   uuidv7(), $1, 'build'::job_name, 'nix_build'::job_kind, '{}', 'x86_64', '{}',
                   '{}'::jsonb, 'queued'::job_state, 0, 3, NULL, 0, NULL,
                   NULL, NULL, '{}', now(), NULL, NULL, now()
                 ) RETURNING id",
                &[&run_row],
            )
            .await
            .unwrap()
            .get(0);

        Fixture {
            _test_database: test_database,
            pool,
            client,
            project_id: crate::types::ProjectId::try_from(project_row).unwrap(),
            run_id: crate::types::RunId::try_from(run_row).unwrap(),
            job_id: crate::types::JobId::try_from(job_row).unwrap(),
        }
    }

    async fn read_delivery(
        pool: &crate::Pool,
        delivery_id: &super::WebhookDeliveryId,
    ) -> super::WebhookDeliveryDetail {
        crate::within(
            crate::Budget::of(1),
            pool.read(async |connection| {
                Ok(super::get_delivery(connection, delivery_id).await?.unwrap())
            }),
        )
        .await
        .unwrap()
    }

    async fn synthetic_delivery_id(
        client: &tokio_postgres::Client,
        kind: super::SyntheticDeliveryKind,
    ) -> super::WebhookDeliveryId {
        let pattern = format!("{}-%", kind.id_prefix());
        let raw: String = client
            .query_one(
                "SELECT delivery_id::text FROM github_webhook_deliveries WHERE delivery_id LIKE $1",
                &[&pattern],
            )
            .await
            .unwrap()
            .get(0);
        super::WebhookDeliveryId::parse(raw).unwrap()
    }

    fn assert_stored(
        delivery: &super::WebhookDeliveryDetail,
        record: &super::WebhookDeliveryOutcomeRecord<'_>,
    ) {
        let summary = &delivery.summary;
        assert_eq!(summary.status, Some(record.status));
        assert_eq!(summary.reason.as_deref(), record.reason);
        assert_eq!(summary.http_status, Some(record.http_status));
        assert_eq!(summary.project_id, record.metadata.project_id);
        assert_eq!(summary.github_repo_id, record.metadata.github_repo_id);
        assert_eq!(summary.action, record.metadata.action);
        assert_eq!(summary.ref_name, record.metadata.ref_name);
        assert_eq!(summary.head_sha, record.metadata.head_sha);
        assert_eq!(summary.actor, record.metadata.actor);
        assert_eq!(summary.run_id, record.run_id);
        assert_eq!(summary.deduplicated_run_id, record.deduplicated_run_id);
        assert_eq!(summary.job_id, record.job_id);
        assert_eq!(delivery.payload.as_deref(), record.payload);
        assert_eq!(
            summary.payload_bytes,
            record.payload.map(|payload| i32::try_from(payload.len()).unwrap()),
        );
        let retention = time::Duration::days(super::WEBHOOK_PAYLOAD_RETENTION_DAYS);
        assert_eq!(
            summary.payload_expires_at,
            record.payload.map(|_| summary.received_at + retention),
        );
        assert_eq!(summary.payload_available, record.payload.is_some());
        assert!(!summary.payload_expired);
    }

    #[tokio::test]
    async fn an_update_and_a_synthetic_insert_store_each_column_of_the_outcome() {
        let fixture = setup().await;
        let event_name = super::WebhookEventName::parse("push").unwrap();
        let metadata = super::WebhookDeliveryMetadata {
            project_id: Some(fixture.project_id),
            github_repo_id: Some(crate::types::PositiveBigint::try_from(987_654).unwrap()),
            action: Some("synchronize".to_owned()),
            ref_name: Some("refs/heads/main".to_owned()),
            head_sha: Some("a".repeat(40)),
            actor: Some("octocat".to_owned()),
        };
        let accepted = super::WebhookDeliveryOutcomeRecord {
            status: crate::types::WebhookDeliveryStatus::Accepted,
            reason: Some("queued build"),
            http_status: 202,
            metadata: metadata.clone(),
            run_id: Some(fixture.run_id),
            deduplicated_run_id: None,
            job_id: Some(fixture.job_id),
            payload: Some(br#"{"event":"accepted"}"#),
        };
        let deduplicated = super::WebhookDeliveryOutcomeRecord {
            status: crate::types::WebhookDeliveryStatus::Deduplicated,
            reason: Some("matched active run"),
            http_status: 200,
            metadata,
            run_id: None,
            deduplicated_run_id: Some(fixture.run_id),
            job_id: None,
            payload: Some(br#"{"event":"deduplicated"}"#),
        };
        let bare = super::WebhookDeliveryOutcomeRecord {
            status: crate::types::WebhookDeliveryStatus::BadRequest,
            reason: None,
            http_status: 400,
            metadata: super::WebhookDeliveryMetadata::default(),
            run_id: None,
            deduplicated_run_id: None,
            job_id: None,
            payload: None,
        };

        for (kind, record) in [
            (super::SyntheticDeliveryKind::Replay, &accepted),
            (super::SyntheticDeliveryKind::Duplicate, &deduplicated),
            (super::SyntheticDeliveryKind::BadRequest, &bare),
        ] {
            let updated_id =
                super::WebhookDeliveryId::parse(format!("updated-{}", kind.id_prefix())).unwrap();
            let returned = crate::within(
                crate::Budget::of(1),
                fixture.pool.write(async |connection| {
                    assert_eq!(
                        super::record_delivery(connection, &updated_id, &event_name).await?,
                        super::RecordDeliveryOutcome::Recorded,
                    );
                    super::record_synthetic_delivery(connection, kind, &event_name, record).await?;
                    super::update_delivery_outcome(connection, &updated_id, record).await
                }),
            )
            .await
            .unwrap();
            let synthetic_id = synthetic_delivery_id(&fixture.client, kind).await;

            let updated = read_delivery(&fixture.pool, &updated_id).await;
            assert_eq!(updated.summary, returned);
            assert_stored(&updated, record);
            assert_stored(&read_delivery(&fixture.pool, &synthetic_id).await, record);
        }
    }

    async fn page_through(
        pool: &crate::Pool,
        scope: super::WebhookDeliveryScope,
    ) -> Vec<(String, bool)> {
        const PAGES_MAX: usize = 8;
        let mut listed = Vec::new();
        let mut before_delivery_id = None;
        for _ in 0..PAGES_MAX {
            let filter = super::WebhookDeliveryFilter {
                scope,
                status: None,
                event_name: None,
                limit: 1,
                before_delivery_id,
            };
            let outcome = crate::within(
                crate::Budget::of(1),
                pool.read(async |connection| super::list_deliveries(connection, &filter).await),
            )
            .await
            .unwrap();
            let super::ListDeliveriesOutcome::Listed(page) = outcome else {
                panic!("the cursor {:?} is not found", filter.before_delivery_id);
            };
            listed.extend(page.deliveries.into_iter().map(|delivery| {
                (delivery.delivery_id.as_str().to_owned(), delivery.payload_available)
            }));
            before_delivery_id = page.next_before_delivery_id;
            if before_delivery_id.is_none() {
                return listed;
            }
        }
        panic!("more than {PAGES_MAX} pages: {listed:?}");
    }

    #[tokio::test]
    async fn each_scope_lists_its_newest_first_and_prunes_the_payloads_past_its_cap() {
        let fixture = setup().await;
        let event_name = super::WebhookEventName::parse("push").unwrap();
        let payload = b"payload";
        let scopes = [
            ("project", super::WebhookDeliveryScope::Project(fixture.project_id)),
            ("unmatched", super::WebhookDeliveryScope::Unmatched),
        ];

        for (prefix, scope) in scopes {
            let project_id = match scope {
                super::WebhookDeliveryScope::Project(project_id) => Some(project_id),
                super::WebhookDeliveryScope::Unmatched => None,
            };
            let record = super::WebhookDeliveryOutcomeRecord {
                status: crate::types::WebhookDeliveryStatus::Ignored,
                reason: None,
                http_status: 200,
                metadata: super::WebhookDeliveryMetadata {
                    project_id,
                    ..super::WebhookDeliveryMetadata::default()
                },
                run_id: None,
                deduplicated_run_id: None,
                job_id: None,
                payload: Some(payload),
            };
            crate::within(
                crate::Budget::of(1),
                fixture.pool.write(async |connection| {
                    let now = connection.now().get();
                    for (suffix, age_minutes) in [("a", 1), ("b", 2), ("c", 2)] {
                        let delivery_id =
                            super::WebhookDeliveryId::parse(format!("{prefix}-{suffix}")).unwrap();
                        let received_at = now - time::Duration::minutes(age_minutes);
                        assert_eq!(
                            super::record_missed_delivery(
                                connection,
                                &delivery_id,
                                &event_name,
                                received_at,
                            )
                            .await?,
                            super::RecordDeliveryOutcome::Recorded,
                        );
                        let summary =
                            super::update_delivery_outcome(connection, &delivery_id, &record)
                                .await?;
                        assert_eq!(summary.received_at, received_at);
                    }
                    Ok(())
                }),
            )
            .await
            .unwrap();
        }

        for (prefix, scope) in scopes {
            assert_eq!(
                page_through(&fixture.pool, scope).await,
                [("a", true), ("c", true), ("b", true)]
                    .map(|(suffix, available)| (format!("{prefix}-{suffix}"), available)),
            );
        }

        let pruned = crate::within(
            crate::Budget::of(1),
            fixture
                .pool
                .write(async |connection| super::prune_expired_payloads(connection, 1).await),
        )
        .await
        .unwrap();
        assert_eq!(pruned.pruned_count, 4);
        assert_eq!(pruned.reclaimed_bytes, 4 * u64::try_from(payload.len()).unwrap());

        for (prefix, scope) in scopes {
            assert_eq!(
                page_through(&fixture.pool, scope).await,
                [("a", true), ("c", false), ("b", false)]
                    .map(|(suffix, available)| (format!("{prefix}-{suffix}"), available)),
            );
        }
    }

    #[tokio::test]
    async fn a_prune_of_more_than_a_batch_leaves_the_rest_to_the_next_one() {
        let fixture = setup().await;
        let batch = i64::from(super::PRUNE_BATCH_MAX.get());
        let cap = super::WEBHOOK_PAYLOAD_CAP_PER_SCOPE;

        for (prefix, expires_in_hours, count) in
            [("expired", -1, batch + 1), ("excess", 1, cap + batch + 1)]
        {
            fixture
                .client
                .execute(
                    "INSERT INTO github_webhook_deliveries (
                       delivery_id, event_name, received_at, payload, payload_bytes,
                       payload_expires_at
                     ) SELECT $1::text || '-' || n, 'push', now(), 'x'::bytea, 1,
                         now() + make_interval(hours => $2)
                       FROM generate_series(1, $3::bigint) AS n",
                    &[&prefix, &expires_in_hours, &count],
                )
                .await
                .unwrap();
            for expected in [super::PRUNE_BATCH_MAX.get(), 1, 0] {
                let pruned = crate::within(
                    crate::Budget::of(1),
                    fixture.pool.write(async |connection| {
                        super::prune_expired_payloads(connection, cap).await
                    }),
                )
                .await
                .unwrap();
                assert_eq!(pruned.pruned_count, u64::from(expected), "{prefix}");
                assert_eq!(pruned.reclaimed_bytes, u64::from(expected), "{prefix}");
            }
        }
    }

    #[tokio::test]
    async fn recovery_state_and_latest_received_at_round_trip() {
        let fixture = setup().await;
        let initial_latest = crate::within(
            crate::Budget::of(1),
            fixture.pool.read(async |connection| super::latest_received_at(connection).await),
        )
        .await
        .unwrap();
        assert_eq!(initial_latest, None);

        let initial_state = crate::within(
            crate::Budget::of(1),
            fixture.pool.read(async |connection| super::load_recovery_state(connection).await),
        )
        .await
        .unwrap();
        assert_eq!(initial_state, None);

        assert!(matches!(
            super::WebhookRecoveryCursor::parse(""),
            Err(super::HeaderTokenError::Empty)
        ));
        assert!(matches!(
            super::WebhookRecoveryCursor::parse("a".repeat(super::HOOK_CURSOR_BYTES_MAX + 1)),
            Err(super::HeaderTokenError::TooLong { .. })
        ));
        assert!(matches!(
            super::WebhookRecoveryCursor::parse("bad cursor"),
            Err(super::HeaderTokenError::InvalidCharacters)
        ));

        let now = fixture.pool.now().get().replace_nanosecond(0).unwrap();
        let older = now - time::Duration::hours(2);
        let newer = now - time::Duration::minutes(15);
        crate::within(
            crate::Budget::of(1),
            fixture.pool.write(async |connection| {
                let event = super::WebhookEventName::parse("push").unwrap();
                let older_id = super::WebhookDeliveryId::parse("older-delivery").unwrap();
                let newer_id = super::WebhookDeliveryId::parse("newer-delivery").unwrap();
                assert_eq!(
                    super::record_missed_delivery(connection, &older_id, &event, older).await?,
                    super::RecordDeliveryOutcome::Recorded,
                );
                assert_eq!(
                    super::record_missed_delivery(connection, &newer_id, &event, newer).await?,
                    super::RecordDeliveryOutcome::Recorded,
                );
                Ok(())
            }),
        )
        .await
        .unwrap();

        let latest = crate::within(
            crate::Budget::of(1),
            fixture.pool.read(async |connection| super::latest_received_at(connection).await),
        )
        .await
        .unwrap();
        assert_eq!(latest, Some(newer));

        let truncated_state = super::WebhookRecoveryState {
            settled_until: None,
            truncated: Some(super::TruncatedRecoveryScan {
                cursor: super::WebhookRecoveryCursor::parse("v1_100").unwrap(),
                since: older,
                recorded_at: newer,
                settled_until: newer,
            }),
        };
        crate::within(
            crate::Budget::of(1),
            fixture.pool.write(async |connection| {
                super::save_recovery_state(connection, &truncated_state).await
            }),
        )
        .await
        .unwrap();
        let loaded = crate::within(
            crate::Budget::of(1),
            fixture.pool.read(async |connection| super::load_recovery_state(connection).await),
        )
        .await
        .unwrap();
        assert_eq!(loaded, Some(truncated_state));

        let settled_state =
            super::WebhookRecoveryState { settled_until: Some(now), truncated: None };
        crate::within(
            crate::Budget::of(1),
            fixture.pool.write(async |connection| {
                super::save_recovery_state(connection, &settled_state).await
            }),
        )
        .await
        .unwrap();
        let loaded = crate::within(
            crate::Budget::of(1),
            fixture.pool.read(async |connection| super::load_recovery_state(connection).await),
        )
        .await
        .unwrap();
        assert_eq!(loaded, Some(settled_state));
    }
}
