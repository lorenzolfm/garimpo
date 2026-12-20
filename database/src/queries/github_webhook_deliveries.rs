use crate::Run as _;
use diesel::BoolExpressionMethods as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const DELIVERY_ID_BYTES_MAX: usize = 128;
pub const EVENT_NAME_BYTES_MAX: usize = 64;
pub const WEBHOOK_PAYLOAD_RETENTION_DAYS: i64 = 7;
pub const WEBHOOK_PAYLOAD_CAP_PER_SCOPE: i64 = 500;
pub const UNVERIFIED_DELIVERY_RETENTION_DAYS: i64 = 7;
pub const UNVERIFIED_PRUNE_BATCH_MAX: u16 = 5_000;
pub const RECORDED_LOOKUP_MAX: u16 = 1_000;
pub const DELIVERY_LIST_LIMIT_DEFAULT: u32 = 50;
pub const DELIVERY_LIST_LIMIT_MAX: u32 = 200;

const _: () = assert!(DELIVERY_ID_BYTES_MAX > 0);
const _: () = assert!(EVENT_NAME_BYTES_MAX > 0);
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
    check_for_backend(diesel::pg::Pg)
)]
struct DeliveryIdRow {
    delivery_id: crate::types::NonEmptyText,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
    check_for_backend(diesel::pg::Pg)
)]
struct DeliveryCursorRow {
    received_at: time::OffsetDateTime,
    delivery_id: crate::types::NonEmptyText,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
    check_for_backend(diesel::pg::Pg)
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
    check_for_backend(diesel::pg::Pg)
)]
struct DeliveryDetailRow {
    #[diesel(embed)]
    summary: DeliverySummaryRow,
    payload: Option<Vec<u8>>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
    check_for_backend(diesel::pg::Pg)
)]
struct PayloadBytesRow {
    payload_bytes: Option<i32>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
    check_for_backend(diesel::pg::Pg)
)]
struct DeliveryHeadRow {
    head_sha: Option<String>,
    received_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::github_webhook_deliveries,
    check_for_backend(diesel::pg::Pg)
)]
struct DeliveryProjectScopeRow {
    project_id: Option<crate::types::ProjectId>,
}

const PRUNE_BATCH_MAX: u16 = 1_000;
const PRUNE_SCOPES_MAX: u16 = 500;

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

pub async fn update_delivery_outcome(
    connection: &mut crate::WriteConnection<'_>,
    delivery_id: &WebhookDeliveryId,
    record: &WebhookDeliveryOutcomeRecord<'_>,
) -> Result<WebhookDeliverySummary, crate::Error> {
    let now = connection.now().get();
    let (payload, payload_bytes, payload_expires_at) = payload_fields(now, record.payload);
    let row: DeliverySummaryRow =
        diesel::update(crate::schema::github_webhook_deliveries::table.find(&delivery_id.0))
            .set((
                crate::schema::github_webhook_deliveries::status.eq(Some(record.status)),
                crate::schema::github_webhook_deliveries::reason.eq(record.reason),
                crate::schema::github_webhook_deliveries::http_status.eq(Some(record.http_status)),
                crate::schema::github_webhook_deliveries::project_id.eq(record.metadata.project_id),
                crate::schema::github_webhook_deliveries::github_repo_id
                    .eq(record.metadata.github_repo_id),
                crate::schema::github_webhook_deliveries::action
                    .eq(record.metadata.action.as_deref()),
                crate::schema::github_webhook_deliveries::ref_name
                    .eq(record.metadata.ref_name.as_deref()),
                crate::schema::github_webhook_deliveries::head_sha
                    .eq(record.metadata.head_sha.as_deref()),
                crate::schema::github_webhook_deliveries::actor
                    .eq(record.metadata.actor.as_deref()),
                crate::schema::github_webhook_deliveries::run_id.eq(record.run_id),
                crate::schema::github_webhook_deliveries::deduplicated_run_id
                    .eq(record.deduplicated_run_id),
                crate::schema::github_webhook_deliveries::job_id.eq(record.job_id),
                crate::schema::github_webhook_deliveries::payload.eq(payload),
                crate::schema::github_webhook_deliveries::payload_bytes.eq(payload_bytes),
                crate::schema::github_webhook_deliveries::payload_expires_at.eq(payload_expires_at),
            ))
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
    let (payload, payload_bytes, payload_expires_at) = payload_fields(now.get(), record.payload);
    let inserted: DeliveryIdRow =
        diesel::insert_into(crate::schema::github_webhook_deliveries::table)
            .values((
                crate::schema::github_webhook_deliveries::delivery_id.eq(&delivery_id.0),
                crate::schema::github_webhook_deliveries::event_name.eq(&event_name.0),
                crate::schema::github_webhook_deliveries::received_at.eq(now),
                crate::schema::github_webhook_deliveries::status.eq(Some(record.status)),
                crate::schema::github_webhook_deliveries::reason.eq(record.reason),
                crate::schema::github_webhook_deliveries::http_status.eq(Some(record.http_status)),
                crate::schema::github_webhook_deliveries::project_id.eq(record.metadata.project_id),
                crate::schema::github_webhook_deliveries::github_repo_id
                    .eq(record.metadata.github_repo_id),
                crate::schema::github_webhook_deliveries::action
                    .eq(record.metadata.action.as_deref()),
                crate::schema::github_webhook_deliveries::ref_name
                    .eq(record.metadata.ref_name.as_deref()),
                crate::schema::github_webhook_deliveries::head_sha
                    .eq(record.metadata.head_sha.as_deref()),
                crate::schema::github_webhook_deliveries::actor
                    .eq(record.metadata.actor.as_deref()),
                crate::schema::github_webhook_deliveries::run_id.eq(record.run_id),
                crate::schema::github_webhook_deliveries::deduplicated_run_id
                    .eq(record.deduplicated_run_id),
                crate::schema::github_webhook_deliveries::job_id.eq(record.job_id),
                crate::schema::github_webhook_deliveries::payload.eq(payload),
                crate::schema::github_webhook_deliveries::payload_bytes.eq(payload_bytes),
                crate::schema::github_webhook_deliveries::payload_expires_at.eq(payload_expires_at),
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
        .order((
            crate::schema::github_webhook_deliveries::received_at.desc(),
            crate::schema::github_webhook_deliveries::delivery_id.desc(),
        ))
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
    let clamped_limit = filter.limit.clamp(1, DELIVERY_LIST_LIMIT_MAX);
    let page_size = u16::try_from(clamped_limit).unwrap_or(u16::MAX);
    let fetch_limit = i64::from(clamped_limit) + 1;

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

    let mut query = crate::schema::github_webhook_deliveries::table
        .select(DeliverySummaryRow::as_select())
        .into_boxed();

    match filter.scope {
        WebhookDeliveryScope::Project(project_id) => {
            query = query
                .filter(crate::schema::github_webhook_deliveries::project_id.eq(Some(project_id)));
        },
        WebhookDeliveryScope::Unmatched => {
            query = query.filter(crate::schema::github_webhook_deliveries::project_id.is_null());
        },
    }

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

    let mut rows: Vec<DeliverySummaryRow> = query
        .order((
            crate::schema::github_webhook_deliveries::received_at.desc(),
            crate::schema::github_webhook_deliveries::delivery_id.desc(),
        ))
        .limit(fetch_limit)
        .load_at_most(connection, page_size.saturating_add(1))
        .await?;

    let target_len = usize::try_from(clamped_limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > target_len;
    if has_more {
        rows.truncate(target_len);
    }
    let deliveries: Vec<WebhookDeliverySummary> =
        rows.into_iter().map(WebhookDeliverySummary::from).collect();
    let next_before_delivery_id = if has_more {
        deliveries.last().map(|delivery| delivery.delivery_id.clone())
    } else {
        None
    };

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
        .limit(i64::from(PRUNE_BATCH_MAX))
        .load_at_most(connection, PRUNE_BATCH_MAX)
        .await?;
    let expired_keys: Vec<_> = expired_ids.into_iter().map(|row| row.delivery_id).collect();
    let mut total = prune_delivery_ids(connection, now, &expired_keys).await?;

    let scopes: Vec<DeliveryProjectScopeRow> = crate::schema::github_webhook_deliveries::table
        .select(DeliveryProjectScopeRow::as_select())
        .filter(crate::schema::github_webhook_deliveries::payload.is_not_null())
        .distinct()
        .limit(i64::from(PRUNE_SCOPES_MAX))
        .load_at_most(connection, PRUNE_SCOPES_MAX)
        .await?;

    for scope in scopes {
        let mut excess_query = crate::schema::github_webhook_deliveries::table
            .select(DeliveryIdRow::as_select())
            .filter(crate::schema::github_webhook_deliveries::payload.is_not_null())
            .into_boxed();
        match scope.project_id {
            Some(project_id) => {
                excess_query = excess_query.filter(
                    crate::schema::github_webhook_deliveries::project_id.eq(Some(project_id)),
                );
            },
            None => {
                excess_query = excess_query
                    .filter(crate::schema::github_webhook_deliveries::project_id.is_null());
            },
        }
        let excess_rows: Vec<DeliveryIdRow> = excess_query
            .order((
                crate::schema::github_webhook_deliveries::received_at.desc(),
                crate::schema::github_webhook_deliveries::delivery_id.desc(),
            ))
            .offset(per_scope_cap)
            .limit(i64::from(PRUNE_BATCH_MAX))
            .load_at_most(connection, PRUNE_BATCH_MAX)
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
