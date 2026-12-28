pub const DELIVERIES_PER_PAGE: u8 = 100;
pub const DELIVERY_PAGES_MAX: u16 = 100;
pub const RECOVERIES_PER_SWEEP_MAX: u16 = 50;
pub const GITHUB_KEEPS_DELIVERIES_FOR: time::Duration = time::Duration::days(3);
pub const SWEEP_OVERLAP: time::Duration = time::Duration::hours(1);

#[expect(clippy::as_conversions, reason = "widening u8 to u16 where From is not const")]
const LOOKUPS_PER_SWEEP_MAX: u16 = (DELIVERY_PAGES_MAX * DELIVERIES_PER_PAGE as u16)
    .div_ceil(database::queries::github_webhook_deliveries::RECORDED_LOOKUP_MAX);

pub const SWEEP_TRANSACTIONS_MAX: u16 = 1 + LOOKUPS_PER_SWEEP_MAX + RECOVERIES_PER_SWEEP_MAX;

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
    pub repository_id: Option<i64>,
    pub delivered_at: time::OffsetDateTime,
    pub status_code: Option<i64>,
}

impl HookDelivery {
    #[must_use]
    pub fn may_be_missed(&self, checking: &std::collections::BTreeSet<i64>) -> bool {
        let answered = self.status_code.is_some_and(|code| (200..500).contains(&code));
        let (event, action) = (self.event.as_str(), self.action.as_deref());
        !answered
            && (project_config::github_event_may_start_ci(event, action)
                || crate::machine_minutes::is_label_change(event, action)
                || (event == "pull_request"
                    && matches!(action, Some("edited" | "closed"))
                    && self
                        .repository_id
                        .map_or(!checking.is_empty(), |id| checking.contains(&id))))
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

struct Missed {
    hook_delivery_id: u64,
    status_code: Option<i64>,
    delivery: crate::github::MissedDelivery,
}

enum ScanEnd {
    Finished,
    Interrupted,
}

struct Scan {
    scanned: u32,
    missed: Vec<Missed>,
    end: ScanEnd,
}

struct Swept {
    summary: SweepSummary,
    end: ScanEnd,
    oldest_unsettled_at: Option<time::OffsetDateTime>,
}

pub struct Sweeper {
    pool: database::Pool,
    github: std::sync::Arc<dyn HookDeliveries>,
    trusted_senders: std::sync::Arc<crate::github::TrustedSenders>,
    settled_until: Option<time::OffsetDateTime>,
}

impl Sweeper {
    #[must_use]
    pub const fn new(
        pool: database::Pool,
        github: std::sync::Arc<dyn HookDeliveries>,
        trusted_senders: std::sync::Arc<crate::github::TrustedSenders>,
    ) -> Self {
        Self { pool, github, trusted_senders, settled_until: None }
    }

    pub async fn sweep(&mut self) -> Result<SweepSummary, SweepError> {
        let started_at = self.pool.now().get();
        let oldest = started_at - GITHUB_KEEPS_DELIVERIES_FOR;
        let since = self.settled_until.map_or(oldest, |until| oldest.max(until - SWEEP_OVERLAP));
        let swept = sweep(&self.pool, &*self.github, &self.trusted_senders, since).await?;
        match swept.end {
            ScanEnd::Finished => {
                let unsettled = swept.oldest_unsettled_at;
                self.settled_until = Some(unsettled.map_or(started_at, |at| at.min(started_at)));
            },
            ScanEnd::Interrupted => {},
        }
        Ok(swept.summary)
    }
}

async fn sweep(
    pool: &database::Pool,
    github: &dyn HookDeliveries,
    trusted_senders: &crate::github::TrustedSenders,
    since: time::OffsetDateTime,
) -> Result<Swept, SweepError> {
    let projects = pool
        .read(async |connection| {
            database::queries::before_merge::enabled_projects(connection).await
        })
        .await?;
    let checking = projects.iter().filter_map(|p| p.github_repo_id.map(|id| *id)).collect();
    let Scan { scanned, missed, end } = scan(github, since, &checking).await?;
    let mut missed = without_recorded(pool, missed).await?;
    missed.sort_by_key(|missed| std::cmp::Reverse(missed.delivery.delivered_at));
    let (taken, left) = missed.split_at(missed.len().min(usize::from(RECOVERIES_PER_SWEEP_MAX)));
    let mut summary = SweepSummary {
        scanned,
        missed: count(missed.len()),
        left: count(left.len()),
        ..Default::default()
    };
    let mut oldest_unsettled_at = left.last().map(|missed| missed.delivery.delivered_at);
    for missed in taken {
        match Box::pin(recover(pool, github, trusted_senders, missed)).await {
            Ok(Recovery::Recovered) => summary.recovered += 1,
            Ok(Recovery::Unrecoverable) => summary.unrecoverable += 1,
            Ok(Recovery::AlreadyRecorded) => {},
            Err(error) => {
                summary.failed += 1;
                let failed_at = missed.delivery.delivered_at;
                oldest_unsettled_at =
                    Some(oldest_unsettled_at.map_or(failed_at, |oldest| oldest.min(failed_at)));
                tracing::warn!(
                    delivery_id = missed.delivery.delivery_id.as_str(),
                    event = missed.delivery.event_name.as_str(),
                    %error,
                    "a missed GitHub webhook was not recovered, and the next sweep retries it"
                );
            },
        }
    }
    Ok(Swept { summary, end, oldest_unsettled_at })
}

fn count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or_else(|_| unreachable!("{length} deliveries in one sweep"))
}

async fn scan(
    github: &dyn HookDeliveries,
    since: time::OffsetDateTime,
    checking: &std::collections::BTreeSet<i64>,
) -> Result<Scan, SweepError> {
    let mut scanned: u32 = 0;
    let mut missed = std::collections::BTreeMap::new();
    let mut cursor: Option<String> = None;
    for page_index in 0..DELIVERY_PAGES_MAX {
        let page = match github.list_hook_deliveries(cursor.as_deref()).await {
            Ok(page) => page,
            Err(error) if page_index == 0 => return Err(SweepError::Listing(error)),
            Err(error) => {
                tracing::warn!(
                    scanned,
                    %since,
                    %error,
                    "GitHub stopped listing webhook deliveries, and the next sweep checks the rest"
                );
                let missed = missed.into_values().collect();
                return Ok(Scan { scanned, missed, end: ScanEnd::Interrupted });
            },
        };
        assert!(page.deliveries.len() <= usize::from(DELIVERIES_PER_PAGE));
        let reached_since = page.deliveries.iter().any(|delivery| delivery.delivered_at < since);
        for delivery in page.deliveries {
            if delivery.delivered_at < since {
                continue;
            }
            scanned += 1;
            if delivery.may_be_missed(checking) {
                keep_earliest(&mut missed, delivery);
            }
        }
        cursor = page.next_cursor;
        if reached_since || cursor.is_none() {
            let missed = missed.into_values().collect();
            return Ok(Scan { scanned, missed, end: ScanEnd::Finished });
        }
    }
    tracing::error!(
        scanned,
        %since,
        "GitHub has more webhook deliveries than one sweep scans, so older ones stay unchecked"
    );
    Ok(Scan { scanned, missed: missed.into_values().collect(), end: ScanEnd::Finished })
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
            let recorded =
                crate::github::record_unrecoverable_delivery(pool, delivery, &reason).await?;
            return Ok(match recorded {
                database::queries::github_webhook_deliveries::RecordDeliveryOutcome::Duplicate => {
                    Recovery::AlreadyRecorded
                },
                database::queries::github_webhook_deliveries::RecordDeliveryOutcome::Recorded => {
                    tracing::error!(
                        delivery_id = delivery.delivery_id.as_str(),
                        event = delivery.event_name.as_str(),
                        delivered_at = %delivery.delivered_at,
                        reason,
                        "a missed GitHub webhook is lost"
                    );
                    Recovery::Unrecoverable
                },
            });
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
