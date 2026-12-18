use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const DELIVERY_ID_BYTES_MAX: usize = 128;
pub const EVENT_NAME_BYTES_MAX: usize = 64;

const _: () = assert!(DELIVERY_ID_BYTES_MAX > 0);
const _: () = assert!(EVENT_NAME_BYTES_MAX > 0);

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookDeliveryId(crate::types::NonEmptyText);

impl WebhookDeliveryId {
    pub fn parse(raw: impl Into<String>) -> Result<Self, HeaderTokenError> {
        let text = parse_token(raw.into(), DELIVERY_ID_BYTES_MAX)?;
        Ok(Self(text))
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

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::github_webhook_deliveries, check_for_backend(diesel::pg::Pg))]
struct DeliveryIdRow {
    delivery_id: crate::types::NonEmptyText,
}

pub async fn record_delivery(
    connection: &mut crate::WriteConnection<'_>,
    delivery_id: &WebhookDeliveryId,
    event_name: &WebhookEventName,
) -> Result<RecordDeliveryOutcome, crate::Error> {
    let now = connection.now();
    let inserted: Option<DeliveryIdRow> =
        diesel::insert_into(crate::schema::github_webhook_deliveries::table)
            .values((
                crate::schema::github_webhook_deliveries::delivery_id.eq(&delivery_id.0),
                crate::schema::github_webhook_deliveries::event_name.eq(&event_name.0),
                crate::schema::github_webhook_deliveries::received_at.eq(now),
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

pub async fn record_deduplication(
    connection: &mut crate::WriteConnection<'_>,
    delivery_id: &WebhookDeliveryId,
    run_id: crate::types::RunId,
) -> Result<(), crate::Error> {
    diesel::update(crate::schema::github_webhook_deliveries::table.find(&delivery_id.0))
        .filter(crate::schema::github_webhook_deliveries::deduplicated_run_id.is_null())
        .set(crate::schema::github_webhook_deliveries::deduplicated_run_id.eq(Some(run_id)))
        .execute_exact(connection, 1)
        .await
}
