pub const DELIVERIES_PER_PAGE: u8 = 100;
pub const DELIVERY_PAGES_MAX: u16 = 100;
pub const RECOVERIES_PER_SWEEP_MAX: u16 = 50;
pub const GITHUB_KEEPS_DELIVERIES_FOR: time::Duration = time::Duration::days(3);
pub const SWEEP_OVERLAP: time::Duration = time::Duration::hours(1);

#[expect(clippy::as_conversions, reason = "widening u8 to u16 where From is not const")]
const LOOKUPS_PER_SWEEP_MAX: u16 = (DELIVERY_PAGES_MAX * DELIVERIES_PER_PAGE as u16)
    .div_ceil(database::queries::github_webhook_deliveries::RECORDED_LOOKUP_MAX);

pub const SWEEP_TRANSACTIONS_MAX: u16 = LOOKUPS_PER_SWEEP_MAX + RECOVERIES_PER_SWEEP_MAX;

const _: () = assert!(DELIVERIES_PER_PAGE > 0 && DELIVERIES_PER_PAGE <= 100);
const _: () = assert!(DELIVERY_PAGES_MAX > 0);
const _: () = assert!(RECOVERIES_PER_SWEEP_MAX > 0);
const _: () = assert!(SWEEP_OVERLAP.whole_seconds() < GITHUB_KEEPS_DELIVERIES_FOR.whole_seconds());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookDelivery {
    pub id: u64,
    pub guid: database::queries::github_webhook_deliveries::WebhookDeliveryId,
    pub event: database::queries::github_webhook_deliveries::WebhookEventName,
    pub action: Option<String>,
    pub delivered_at: time::OffsetDateTime,
    pub status_code: i64,
}

impl HookDelivery {
    #[must_use]
    pub fn may_be_missed(&self) -> bool {
        let answered = (200..500).contains(&self.status_code);
        !answered
            && project_config::github_event_may_start_ci(
                self.event.as_str(),
                self.action.as_deref(),
            )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookDeliveryPage {
    pub deliveries: Vec<HookDelivery>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookDeliveryError {
    Unavailable(String),
    Unusable(String),
}

impl std::fmt::Display for HookDeliveryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(message) | Self::Unusable(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for HookDeliveryError {}

pub type HookAnswer<'a, T> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, HookDeliveryError>> + Send + 'a>>;

pub trait HookDeliveries: Send + Sync + 'static {
    fn list_hook_deliveries<'a>(
        &'a self,
        cursor: Option<&'a str>,
    ) -> HookAnswer<'a, HookDeliveryPage>;

    fn fetch_hook_payload(&self, id: u64) -> HookAnswer<'_, Vec<u8>>;
}

#[derive(Debug)]
pub enum SweepError {
    Database(database::Error),
    Listing(HookDeliveryError),
}

impl std::fmt::Display for SweepError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => error.fmt(formatter),
            Self::Listing(error) => write!(formatter, "listing the App's deliveries: {error}"),
        }
    }
}

impl std::error::Error for SweepError {}

impl From<database::Error> for SweepError {
    fn from(error: database::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[must_use]
pub struct SweepSummary {
    pub scanned: u32,
    pub missed: u32,
    pub recovered: u32,
    pub unrecoverable: u32,
    pub failed: u32,
    pub left: u32,
}

impl SweepSummary {
    const fn is_complete(self) -> bool {
        self.failed == 0 && self.left == 0
    }
}

struct Missed {
    hook_delivery_id: u64,
    status_code: i64,
    delivery: crate::github::MissedDelivery,
}

struct Scan {
    scanned: u32,
    missed: Vec<Missed>,
}

pub struct Sweeper {
    pool: database::Pool,
    github: std::sync::Arc<dyn HookDeliveries>,
    trusted_senders: std::sync::Arc<crate::github::TrustedSenders>,
    complete_until: Option<time::OffsetDateTime>,
}

impl Sweeper {
    #[must_use]
    pub const fn new(
        pool: database::Pool,
        github: std::sync::Arc<dyn HookDeliveries>,
        trusted_senders: std::sync::Arc<crate::github::TrustedSenders>,
    ) -> Self {
        Self { pool, github, trusted_senders, complete_until: None }
    }

    pub async fn sweep(&mut self) -> Result<SweepSummary, SweepError> {
        let started_at = self.pool.now().get();
        let oldest = started_at - GITHUB_KEEPS_DELIVERIES_FOR;
        let since = self.complete_until.map_or(oldest, |until| oldest.max(until - SWEEP_OVERLAP));
        let summary = sweep(&self.pool, &*self.github, &self.trusted_senders, since).await?;
        if summary.is_complete() {
            self.complete_until = Some(started_at);
        }
        Ok(summary)
    }
}

async fn sweep(
    pool: &database::Pool,
    github: &dyn HookDeliveries,
    trusted_senders: &crate::github::TrustedSenders,
    since: time::OffsetDateTime,
) -> Result<SweepSummary, SweepError> {
    let Scan { scanned, missed } = scan(github, since).await?;
    let mut missed = without_recorded(pool, missed).await?;
    missed.sort_by_key(|missed| std::cmp::Reverse(missed.delivery.delivered_at));
    let mut summary = SweepSummary { scanned, missed: count(missed.len()), ..Default::default() };
    summary.left = summary.missed;
    for missed in missed.iter().take(usize::from(RECOVERIES_PER_SWEEP_MAX)) {
        summary.left -= 1;
        match Box::pin(recover(pool, github, trusted_senders, missed)).await {
            Ok(Recovery::Recovered) => summary.recovered += 1,
            Ok(Recovery::Unrecoverable) => summary.unrecoverable += 1,
            Ok(Recovery::AlreadyRecorded) => {},
            Err(error) => {
                summary.failed += 1;
                tracing::warn!(
                    delivery_id = missed.delivery.delivery_id.as_str(),
                    event = missed.delivery.event_name.as_str(),
                    %error,
                    "a missed GitHub webhook was not recovered, and the next sweep retries it"
                );
            },
        }
    }
    Ok(summary)
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or_else(|_| unreachable!("{length} deliveries in one sweep"))
}

async fn scan(
    github: &dyn HookDeliveries,
    since: time::OffsetDateTime,
) -> Result<Scan, SweepError> {
    let mut scanned: u32 = 0;
    let mut missed = std::collections::BTreeMap::new();
    let mut cursor: Option<String> = None;
    for _ in 0..DELIVERY_PAGES_MAX {
        let page =
            github.list_hook_deliveries(cursor.as_deref()).await.map_err(SweepError::Listing)?;
        assert!(page.deliveries.len() <= usize::from(DELIVERIES_PER_PAGE));
        let reached_since = page.deliveries.iter().any(|delivery| delivery.delivered_at < since);
        for delivery in page.deliveries {
            if delivery.delivered_at < since {
                continue;
            }
            scanned += 1;
            if delivery.may_be_missed() {
                keep_earliest(&mut missed, delivery);
            }
        }
        cursor = page.next_cursor;
        if reached_since || cursor.is_none() {
            return Ok(Scan { scanned, missed: missed.into_values().collect() });
        }
    }
    tracing::error!(
        scanned,
        %since,
        "GitHub has more webhook deliveries than one sweep scans, so older ones stay unchecked"
    );
    Ok(Scan { scanned, missed: missed.into_values().collect() })
}

fn keep_earliest(
    missed: &mut std::collections::BTreeMap<
        database::queries::github_webhook_deliveries::WebhookDeliveryId,
        Missed,
    >,
    delivery: HookDelivery,
) {
    let found = Missed {
        hook_delivery_id: delivery.id,
        status_code: delivery.status_code,
        delivery: crate::github::MissedDelivery {
            delivery_id: delivery.guid.clone(),
            event_name: delivery.event,
            delivered_at: delivery.delivered_at,
        },
    };
    match missed.entry(delivery.guid) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(found);
        },
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            if found.delivery.delivered_at < entry.get().delivery.delivered_at {
                entry.insert(found);
            }
        },
    }
}

async fn without_recorded(
    pool: &database::Pool,
    mut missed: Vec<Missed>,
) -> Result<Vec<Missed>, database::Error> {
    let ids: Vec<_> = missed.iter().map(|missed| missed.delivery.delivery_id.clone()).collect();
    let per_lookup = usize::from(database::queries::github_webhook_deliveries::RECORDED_LOOKUP_MAX);
    for chunk in ids.chunks(per_lookup) {
        let chunk = chunk.to_vec();
        let recorded = pool
            .read(async move |connection| {
                database::queries::github_webhook_deliveries::recorded_among(connection, &chunk)
                    .await
            })
            .await?;
        missed.retain(|missed| !recorded.contains(&missed.delivery.delivery_id));
    }
    Ok(missed)
}

enum Recovery {
    Recovered,
    Unrecoverable,
    AlreadyRecorded,
}

async fn recover(
    pool: &database::Pool,
    github: &dyn HookDeliveries,
    trusted_senders: &crate::github::TrustedSenders,
    missed: &Missed,
) -> Result<Recovery, Box<dyn std::error::Error + Send + Sync>> {
    let payload = match github.fetch_hook_payload(missed.hook_delivery_id).await {
        Ok(payload) if payload.len() <= crate::github::WEBHOOK_PAYLOAD_BYTES_MAX => Ok(payload),
        Ok(payload) => Err(format!("the payload is {} bytes", payload.len())),
        Err(HookDeliveryError::Unusable(message)) => Err(message),
        Err(error @ HookDeliveryError::Unavailable(_)) => return Err(error.into()),
    };
    let delivery = &missed.delivery;
    let payload = match payload {
        Ok(payload) => payload,
        Err(reason) => {
            let reason = format!("missed, and its payload cannot be recovered: {reason}");
            crate::github::record_unrecoverable_delivery(pool, delivery, &reason).await?;
            tracing::error!(
                delivery_id = delivery.delivery_id.as_str(),
                event = delivery.event_name.as_str(),
                delivered_at = %delivery.delivered_at,
                reason,
                "a missed GitHub webhook is lost"
            );
            return Ok(Recovery::Unrecoverable);
        },
    };
    let outcome =
        crate::github::recover_webhook_delivery(pool, trusted_senders, delivery, &payload).await?;
    match outcome {
        crate::github::RecoverDeliveryOutcome::AlreadyRecorded => Ok(Recovery::AlreadyRecorded),
        crate::github::RecoverDeliveryOutcome::Recovered(summary) => {
            tracing::info!(
                delivery_id = delivery.delivery_id.as_str(),
                event = delivery.event_name.as_str(),
                delivered_at = %delivery.delivered_at,
                missed_status = missed.status_code,
                status = ?summary.status,
                reason = summary.reason,
                head_sha = summary.head_sha,
                run_id = summary.run_id.or(summary.deduplicated_run_id).map(|id| *id),
                "recovered a missed GitHub webhook"
            );
            Ok(Recovery::Recovered)
        },
    }
}
