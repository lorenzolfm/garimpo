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
    now: time::OffsetDateTime,
    record: &'a WebhookDeliveryOutcomeRecord<'a>,
) -> OutcomeColumns<'a> {
    let (payload, payload_bytes, payload_expires_at) = payload_fields(now, record.payload);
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
    let now = connection.now().get();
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
                outcome_columns(now.get(), record),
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

    let mut rows: Vec<DeliverySummaryRow> = query
        .order(newest_delivery_order())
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

    fn assert_outcome_columns_match(
        updated: &super::WebhookDeliveryDetail,
        synthetic: &super::WebhookDeliveryDetail,
    ) {
        assert_eq!(updated.summary.status, synthetic.summary.status);
        assert_eq!(updated.summary.reason, synthetic.summary.reason);
        assert_eq!(updated.summary.http_status, synthetic.summary.http_status);
        assert_eq!(updated.summary.project_id, synthetic.summary.project_id);
        assert_eq!(updated.summary.github_repo_id, synthetic.summary.github_repo_id);
        assert_eq!(updated.summary.action, synthetic.summary.action);
        assert_eq!(updated.summary.ref_name, synthetic.summary.ref_name);
        assert_eq!(updated.summary.head_sha, synthetic.summary.head_sha);
        assert_eq!(updated.summary.actor, synthetic.summary.actor);
        assert_eq!(updated.summary.run_id, synthetic.summary.run_id);
        assert_eq!(updated.summary.deduplicated_run_id, synthetic.summary.deduplicated_run_id);
        assert_eq!(updated.summary.job_id, synthetic.summary.job_id);
        assert_eq!(updated.payload, synthetic.payload);
        assert_eq!(updated.summary.payload_bytes, synthetic.summary.payload_bytes);
        assert_eq!(updated.summary.payload_expires_at, synthetic.summary.payload_expires_at);
        assert_eq!(updated.summary.payload_available, synthetic.summary.payload_available);
        assert_eq!(updated.summary.payload_expired, synthetic.summary.payload_expired);
    }

    #[tokio::test]
    async fn update_delivery_outcome_and_record_synthetic_delivery_persist_identical_columns() {
        let fixture = setup().await;
        let event_name = super::WebhookEventName::parse("push").unwrap();
        let github_repo_id = crate::types::PositiveBigint::try_from(987_654).unwrap();
        let accepted_payload = br#"{"event":"accepted","ref":"refs/heads/main"}"#;
        let deduplicated_payload = br#"{"event":"deduplicated","ref":"refs/heads/main"}"#;

        let base_metadata = super::WebhookDeliveryMetadata {
            project_id: Some(fixture.project_id),
            github_repo_id: Some(github_repo_id),
            action: Some("synchronize".to_owned()),
            ref_name: Some("refs/heads/main".to_owned()),
            head_sha: Some("a".repeat(40)),
            actor: Some("octocat".to_owned()),
        };

        let accepted_record = super::WebhookDeliveryOutcomeRecord {
            status: crate::types::WebhookDeliveryStatus::Accepted,
            reason: Some("queued build"),
            http_status: 202,
            metadata: base_metadata.clone(),
            run_id: Some(fixture.run_id),
            deduplicated_run_id: None,
            job_id: Some(fixture.job_id),
            payload: Some(accepted_payload),
        };
        let accepted_id = super::WebhookDeliveryId::parse("delivery-accepted-1").unwrap();

        let deduplicated_record = super::WebhookDeliveryOutcomeRecord {
            status: crate::types::WebhookDeliveryStatus::Deduplicated,
            reason: Some("matched active run"),
            http_status: 200,
            metadata: base_metadata,
            run_id: None,
            deduplicated_run_id: Some(fixture.run_id),
            job_id: None,
            payload: Some(deduplicated_payload),
        };
        let deduplicated_id = super::WebhookDeliveryId::parse("delivery-dedup-1").unwrap();

        crate::within(
            crate::Budget::of(1),
            fixture.pool.write(async |connection| {
                assert_eq!(
                    super::record_delivery(connection, &accepted_id, &event_name).await?,
                    super::RecordDeliveryOutcome::Recorded,
                );
                let accepted_summary =
                    super::update_delivery_outcome(connection, &accepted_id, &accepted_record)
                        .await?;
                assert_eq!(accepted_summary.delivery_id, accepted_id);
                super::record_synthetic_delivery(
                    connection,
                    super::SyntheticDeliveryKind::Replay,
                    &event_name,
                    &accepted_record,
                )
                .await?;

                assert_eq!(
                    super::record_delivery(connection, &deduplicated_id, &event_name).await?,
                    super::RecordDeliveryOutcome::Recorded,
                );
                let dedup_summary = super::update_delivery_outcome(
                    connection,
                    &deduplicated_id,
                    &deduplicated_record,
                )
                .await?;
                assert_eq!(dedup_summary.delivery_id, deduplicated_id);
                super::record_synthetic_delivery(
                    connection,
                    super::SyntheticDeliveryKind::Duplicate,
                    &event_name,
                    &deduplicated_record,
                )
                .await?;
                Ok(())
            }),
        )
        .await
        .unwrap();

        let synthetic_accepted_raw: String = fixture
            .client
            .query_one(
                "SELECT delivery_id::text FROM github_webhook_deliveries \
                 WHERE delivery_id LIKE 'replay-%'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        let synthetic_dedup_raw: String = fixture
            .client
            .query_one(
                "SELECT delivery_id::text FROM github_webhook_deliveries \
                 WHERE delivery_id LIKE 'dup-%'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        let synthetic_accepted_id =
            super::WebhookDeliveryId::parse(synthetic_accepted_raw).unwrap();
        let synthetic_dedup_id = super::WebhookDeliveryId::parse(synthetic_dedup_raw).unwrap();

        let updated_accepted = read_delivery(&fixture.pool, &accepted_id).await;
        let synthetic_accepted = read_delivery(&fixture.pool, &synthetic_accepted_id).await;
        let updated_dedup = read_delivery(&fixture.pool, &deduplicated_id).await;
        let synthetic_dedup = read_delivery(&fixture.pool, &synthetic_dedup_id).await;

        assert_eq!(
            updated_accepted.summary.status,
            Some(crate::types::WebhookDeliveryStatus::Accepted),
        );
        assert_eq!(updated_accepted.summary.run_id, Some(fixture.run_id));
        assert_eq!(updated_accepted.summary.job_id, Some(fixture.job_id));
        assert_eq!(
            updated_accepted.summary.payload_bytes,
            i32::try_from(accepted_payload.len()).ok(),
        );
        assert!(updated_accepted.summary.payload_expires_at.is_some());
        assert_outcome_columns_match(&updated_accepted, &synthetic_accepted);

        assert_eq!(
            updated_dedup.summary.status,
            Some(crate::types::WebhookDeliveryStatus::Deduplicated),
        );
        assert_eq!(updated_dedup.summary.deduplicated_run_id, Some(fixture.run_id));
        assert_eq!(
            updated_dedup.summary.payload_bytes,
            i32::try_from(deduplicated_payload.len()).ok(),
        );
        assert!(updated_dedup.summary.payload_expires_at.is_some());
        assert_outcome_columns_match(&updated_dedup, &synthetic_dedup);
    }

    #[tokio::test]
    async fn project_scope_and_newest_ordering_apply_across_list_and_prune() {
        let fixture = setup().await;
        let event_name = super::WebhookEventName::parse("push").unwrap();
        let project_a = super::WebhookDeliveryId::parse("delivery-a").unwrap();
        let project_b = super::WebhookDeliveryId::parse("delivery-b").unwrap();
        let unmatched_a = super::WebhookDeliveryId::parse("unmatched-a").unwrap();
        let unmatched_b = super::WebhookDeliveryId::parse("unmatched-b").unwrap();

        let project_record = super::WebhookDeliveryOutcomeRecord {
            status: crate::types::WebhookDeliveryStatus::Ignored,
            reason: None,
            http_status: 200,
            metadata: super::WebhookDeliveryMetadata {
                project_id: Some(fixture.project_id),
                ..super::WebhookDeliveryMetadata::default()
            },
            run_id: None,
            deduplicated_run_id: None,
            job_id: None,
            payload: Some(b"project-payload"),
        };
        let unmatched_record = super::WebhookDeliveryOutcomeRecord {
            status: crate::types::WebhookDeliveryStatus::Ignored,
            reason: None,
            http_status: 200,
            metadata: super::WebhookDeliveryMetadata::default(),
            run_id: None,
            deduplicated_run_id: None,
            job_id: None,
            payload: Some(b"unmatched-payload"),
        };

        crate::within(
            crate::Budget::of(1),
            fixture.pool.write(async |connection| {
                for id in [&project_a, &project_b] {
                    assert_eq!(
                        super::record_delivery(connection, id, &event_name).await?,
                        super::RecordDeliveryOutcome::Recorded,
                    );
                    let summary =
                        super::update_delivery_outcome(connection, id, &project_record).await?;
                    assert_eq!(summary.project_id, Some(fixture.project_id));
                }
                for id in [&unmatched_a, &unmatched_b] {
                    assert_eq!(
                        super::record_delivery(connection, id, &event_name).await?,
                        super::RecordDeliveryOutcome::Recorded,
                    );
                    let summary =
                        super::update_delivery_outcome(connection, id, &unmatched_record).await?;
                    assert_eq!(summary.project_id, None);
                }
                Ok(())
            }),
        )
        .await
        .unwrap();

        let (project_page, unmatched_page) = crate::within(
            crate::Budget::of(1),
            fixture.pool.read(async |connection| {
                let project_page = super::list_deliveries(
                    connection,
                    &super::WebhookDeliveryFilter {
                        scope: super::WebhookDeliveryScope::Project(fixture.project_id),
                        status: None,
                        event_name: None,
                        limit: 10,
                        before_delivery_id: None,
                    },
                )
                .await?;
                let unmatched_page = super::list_deliveries(
                    connection,
                    &super::WebhookDeliveryFilter {
                        scope: super::WebhookDeliveryScope::Unmatched,
                        status: None,
                        event_name: None,
                        limit: 10,
                        before_delivery_id: None,
                    },
                )
                .await?;
                Ok((project_page, unmatched_page))
            }),
        )
        .await
        .unwrap();

        let super::ListDeliveriesOutcome::Listed(project_page) = project_page else {
            panic!("expected listed project page");
        };
        let super::ListDeliveriesOutcome::Listed(unmatched_page) = unmatched_page else {
            panic!("expected listed unmatched page");
        };
        assert_eq!(
            project_page.deliveries.iter().map(|d| d.delivery_id.as_str()).collect::<Vec<_>>(),
            vec!["delivery-b", "delivery-a"],
        );
        assert_eq!(
            unmatched_page.deliveries.iter().map(|d| d.delivery_id.as_str()).collect::<Vec<_>>(),
            vec!["unmatched-b", "unmatched-a"],
        );

        let pruned = crate::within(
            crate::Budget::of(1),
            fixture
                .pool
                .write(async |connection| super::prune_expired_payloads(connection, 1).await),
        )
        .await
        .unwrap();
        assert_eq!(pruned.pruned_count, 2);

        let pa = read_delivery(&fixture.pool, &project_a).await;
        let pb = read_delivery(&fixture.pool, &project_b).await;
        let ua = read_delivery(&fixture.pool, &unmatched_a).await;
        let ub = read_delivery(&fixture.pool, &unmatched_b).await;
        assert!(pa.payload.is_none());
        assert!(pb.payload.is_some());
        assert!(ua.payload.is_none());
        assert!(ub.payload.is_some());
    }
}
