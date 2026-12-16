#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
struct Sighting {
    #[serde(with = "time::serde::rfc3339")]
    last_seen: time::OffsetDateTime,
    resolved: bool,
}

#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct TriageNotification {
    sightings: std::collections::BTreeMap<sentinel::fingerprint::Fingerprint, Sighting>,
}

impl crate::outbox::Message for TriageNotification {
    const ADDRESS: crate::outbox::Address = crate::outbox::Address::new("sentinel-webhook-triage");
    const KIND: crate::outbox::Kind = crate::outbox::Kind::Lasting;
    const CONCURRENCY: crate::outbox::Concurrency = crate::outbox::Concurrency::Serial;
}

impl TriageNotification {
    pub(super) fn contains(&self, fp: sentinel::fingerprint::Fingerprint) -> bool {
        self.sightings.contains_key(&fp)
    }

    pub(super) fn matches(
        &self,
        fp: sentinel::fingerprint::Fingerprint,
        row: &database::queries::sentinel::SentinelFinding,
        resolved: bool,
    ) -> bool {
        self.sightings.get(&fp).is_some_and(|sighting| {
            sighting.last_seen == row.last_seen
                && sighting.resolved == resolved
                && resolved == (*row.absent_sweeps > 0)
        })
    }
}

pub(super) fn superseded(
    finding: &sentinel::finding::Finding,
    row: &database::queries::sentinel::SentinelFinding,
) -> bool {
    let sentinel::finding::Evidence::Alert(incoming) = finding.evidence() else {
        return false;
    };
    let Ok(sentinel::finding::Evidence::Alert(previous)) =
        serde_json::from_value(row.evidence_json.clone())
    else {
        return false;
    };
    incoming.starts_at() < previous.starts_at()
        || (incoming.starts_at() == previous.starts_at()
            && previous.ends_at().is_some()
            && incoming.ends_at() <= previous.ends_at())
}

pub async fn record(
    pool: &database::Pool,
    batch: sentinel::webhook::Notification,
) -> Result<(), database::Error> {
    if batch.observations().is_empty() {
        return Ok(());
    }
    pool.write(async move |connection| {
        let now = connection.now().get();
        let mut notification = TriageNotification::default();
        for observation in batch.observations() {
            let finding = &observation.finding;
            let fp = crate::sentinel::db_fingerprint(finding.fingerprint());
            let existing =
                database::queries::sentinel::get_finding_for_update(connection, &fp).await?;
            if existing.as_ref().is_some_and(|row| superseded(finding, row)) {
                continue;
            }

            let resolved = observation.resolved_at.is_some();
            let mut seen_at = observation.resolved_at.unwrap_or(now).min(now);
            let mut state = database::types::sentinel::SentinelFindingState::Held;
            if let Some(row) = &existing {
                seen_at = seen_at.max(row.last_seen);
                state = match row.state {
                    database::types::sentinel::SentinelFindingState::Quiet if !resolved => {
                        database::types::sentinel::SentinelFindingState::Open
                    },
                    state => state,
                };
            }
            let observed = crate::sentinel::observed_finding(
                finding,
                seen_at,
                state,
                existing
                    .as_ref()
                    .and_then(database::queries::sentinel::SentinelFinding::issue_link),
                existing.as_ref().and_then(|row| row.hold_reason.clone()),
                existing.as_ref().and_then(|row| row.mute_reason.clone()),
            );
            let row = if resolved {
                database::queries::sentinel::upsert_resolved_finding(
                    connection,
                    &observed,
                    existing.as_ref(),
                )
                .await?
            } else {
                database::queries::sentinel::upsert_observed_finding(connection, &observed).await?
            };
            crate::sentinel::insert_sighting(connection, &observed).await?;
            notification
                .sightings
                .insert(finding.fingerprint(), Sighting { last_seen: row.last_seen, resolved });
        }
        if !notification.sightings.is_empty() {
            let message = crate::outbox::Outgoing::new(&notification).unwrap_or_else(|error| {
                unreachable!(
                    "a bounded group of fingerprint and time pairs fits the outbox: {error}"
                )
            });
            crate::outbox::send(connection, &message).await?;
        }
        Ok(())
    })
    .await
}

pub struct NotificationFindings {
    pub active: Vec<sentinel::finding::Finding>,
    pub tracked: Vec<sentinel::triage::TrackedFinding>,
}

pub async fn load(
    pool: &database::Pool,
    notification: TriageNotification,
) -> Result<NotificationFindings, database::Error> {
    pool.read(async move |connection| {
        let mut active = Vec::new();
        let mut tracked = Vec::new();
        for (&fp, sighting) in &notification.sightings {
            let key = crate::sentinel::db_fingerprint(fp);
            let Some(row) = database::queries::sentinel::get_finding(connection, &key).await?
            else {
                continue;
            };
            if !notification.matches(fp, &row, sighting.resolved) {
                continue;
            }
            let finding = match crate::sentinel::reconstruct_finding(&row) {
                Ok(finding) => finding,
                Err(error) => {
                    tracing::error!(%fp, %error, "could not reconstruct Sentinel webhook finding");
                    continue;
                },
            };
            tracked.push(sentinel::triage::TrackedFinding {
                fingerprint: fp,
                probe: finding.probe().clone(),
                subject: finding.subject().clone(),
                severity: finding.severity(),
                title: finding.title().to_owned(),
                last_seen: row.last_seen,
                absent_sweeps: u32::try_from(*row.absent_sweeps).unwrap_or_default(),
                quiet_notified_at: row.quiet_notified_at,
                mute_reason: row.mute_reason.as_ref().map(|reason| (**reason).to_owned()),
            });
            if !sighting.resolved {
                active.push(finding);
            }
        }
        Ok(NotificationFindings { active, tracked })
    })
    .await
}
