const FINDINGS_LIMIT: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(sentinel::webhook::FINDINGS_MAX).unwrap();

#[derive(Debug, Clone, Copy, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Revision {
    #[default]
    Legacy,
    Recorded(std::num::NonZeroU64),
    Refresh(std::num::NonZeroU64),
}

impl Revision {
    fn for_sighting(id: database::types::SentinelSightingId, refresh: bool) -> Self {
        let id = u64::try_from(*id)
            .ok()
            .and_then(std::num::NonZeroU64::new)
            .unwrap_or_else(|| unreachable!("sighting IDs are positive"));
        if refresh { Self::Refresh(id) } else { Self::Recorded(id) }
    }

    fn is_current(self, latest: Option<&database::types::SentinelSightingId>) -> bool {
        match self {
            Self::Legacy => true,
            Self::Recorded(id) | Self::Refresh(id) => {
                latest.is_some_and(|latest| u64::try_from(**latest) == Ok(id.get()))
            },
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
struct Sighting {
    #[serde(with = "time::serde::rfc3339")]
    last_seen: time::OffsetDateTime,
    resolved: bool,
    #[serde(default)]
    revision: Revision,
}

#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct TriageNotification {
    #[serde(deserialize_with = "bounded_sightings")]
    sightings: std::collections::BTreeMap<sentinel::fingerprint::Fingerprint, Sighting>,
}

fn bounded_sightings<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<std::collections::BTreeMap<sentinel::fingerprint::Fingerprint, Sighting>, D::Error> {
    let sightings =
        <std::collections::BTreeMap<_, _> as serde::Deserialize>::deserialize(deserializer)?;
    if sightings.len() > usize::from(sentinel::webhook::FINDINGS_MAX) {
        return Err(serde::de::Error::custom("too many Sentinel webhook sightings"));
    }
    Ok(sightings)
}

impl crate::outbox::Message for TriageNotification {
    const ADDRESS: crate::outbox::Address = crate::outbox::Address::new("sentinel-webhook-triage");
    const KIND: crate::outbox::Kind = crate::outbox::Kind::Lasting;
    const CONCURRENCY: crate::outbox::Concurrency = crate::outbox::Concurrency::Serial;
}

impl TriageNotification {
    #[must_use]
    pub fn findings_to_refresh(
        &self,
    ) -> std::collections::BTreeSet<sentinel::fingerprint::Fingerprint> {
        self.sightings
            .iter()
            .filter_map(|(&fp, sighting)| {
                matches!(sighting.revision, Revision::Refresh(_)).then_some(fp)
            })
            .collect()
    }

    async fn current_findings(
        &self,
        connection: &mut database::ReadConnection<'_>,
    ) -> Result<
        Vec<(sentinel::fingerprint::Fingerprint, database::queries::sentinel::SentinelFinding)>,
        database::Error,
    > {
        let keys: Vec<_> =
            self.sightings.keys().copied().map(crate::sentinel::db_fingerprint).collect();
        let latest: std::collections::BTreeMap<_, _> =
            database::queries::sentinel::latest_sightings(connection, &keys, FINDINGS_LIMIT)
                .await?
                .into_iter()
                .map(|row| (row.fingerprint, row.id))
                .collect();
        let rows =
            database::queries::sentinel::findings_by_fingerprint(connection, &keys, FINDINGS_LIMIT)
                .await?;
        let mut current = Vec::with_capacity(rows.len());
        for row in rows {
            let fp = sentinel::fingerprint::Fingerprint::parse(row.fingerprint.as_str())
                .unwrap_or_else(|_| unreachable!("database fingerprint is valid"));
            let sighting = &self.sightings[&fp];
            if sighting.revision.is_current(latest.get(&row.fingerprint))
                && sighting.last_seen == row.last_seen
                && (matches!(sighting.revision, Revision::Refresh(_))
                    || sighting.resolved == (*row.absent_sweeps > 0))
            {
                current.push((fp, row));
            }
        }
        Ok(current)
    }
}

pub(super) fn stored_alert(
    row: &database::queries::sentinel::SentinelFinding,
) -> Option<sentinel::finding::AlertEvidence> {
    if row.kind != database::types::sentinel::SentinelProbeKind::Alert {
        return None;
    }
    match serde_json::from_value(row.evidence_json.clone()) {
        Ok(sentinel::finding::Evidence::Alert(alert)) => Some(alert),
        _ => None,
    }
}

pub async fn record(
    pool: &database::Pool,
    batch: sentinel::webhook::Notification,
) -> Result<(), database::Error> {
    if batch.findings().is_empty() {
        return Ok(());
    }
    pool.write(async move |connection| {
        let now = connection.now().get();
        let mut notification = TriageNotification::default();
        for finding in batch.findings() {
            let fp = crate::sentinel::db_fingerprint(finding.fingerprint());
            let existing =
                database::queries::sentinel::get_finding_for_update(connection, &fp).await?;
            let incoming = finding.alert().unwrap_or_else(|| unreachable!("signed alert"));
            let previous = existing.as_ref().and_then(stored_alert);
            if previous.as_ref().is_some_and(|old| old.supersedes(incoming)) {
                continue;
            }
            let shared = incoming.instances() == sentinel::finding::AlertInstances::Shared
                || previous.as_ref().is_some_and(|old| !incoming.same_instance(old));
            let resolved = incoming.ends_at().is_some();
            let verify_recurrence = !resolved
                && existing.as_ref().is_some_and(|row| {
                    *row.absent_sweeps > 0
                        && previous.as_ref().is_some_and(|old| {
                            old.same_instance(incoming) && old.starts_at() == incoming.starts_at()
                        })
                });
            let seen_at = incoming.ends_at().unwrap_or(now).min(now);
            let seen_at = existing.as_ref().map_or(seen_at, |row| seen_at.max(row.last_seen));
            let state = match existing.as_ref().map(|row| row.state) {
                Some(database::types::sentinel::SentinelFindingState::Quiet) if !resolved => {
                    database::types::sentinel::SentinelFindingState::Open
                },
                Some(state) => state,
                None => database::types::sentinel::SentinelFindingState::Held,
            };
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
            let last_seen = if verify_recurrence && let Some(row) = &existing {
                row.last_seen
            } else if shared && let (Some(row), Some(mut old)) = (&existing, previous) {
                old.mark_shared();
                let evidence = serde_json::to_value(sentinel::finding::Evidence::Alert(old))
                    .unwrap_or_else(|_| unreachable!("alert evidence serializes"));
                database::queries::sentinel::update_alert_observation(
                    connection,
                    row,
                    &evidence,
                    if resolved { seen_at } else { row.last_seen },
                )
                .await?
                .last_seen
            } else if resolved {
                database::queries::sentinel::upsert_resolved_finding(
                    connection,
                    &observed,
                    existing.as_ref(),
                )
                .await?
                .last_seen
            } else {
                database::queries::sentinel::upsert_observed_finding(connection, &observed)
                    .await?
                    .last_seen
            };
            let sighting = crate::sentinel::insert_sighting(connection, &observed).await?;
            let revision = Revision::for_sighting(sighting, shared || verify_recurrence);
            notification
                .sightings
                .insert(finding.fingerprint(), Sighting { last_seen, resolved, revision });
        }
        if !notification.sightings.is_empty() {
            send(connection, &notification).await?;
        }
        Ok(())
    })
    .await
}

async fn send(
    connection: &mut database::WriteConnection<'_>,
    notification: &TriageNotification,
) -> Result<(), database::Error> {
    let message = crate::outbox::Outgoing::new(notification)
        .unwrap_or_else(|_| unreachable!("bounded webhook notification fits the outbox"));
    crate::outbox::send(connection, &message).await?;
    Ok(())
}

pub(super) async fn retriage_after_close(
    connection: &mut database::WriteConnection<'_>,
    row: &database::queries::sentinel::SentinelFinding,
) -> Result<(), database::Error> {
    let fp = sentinel::fingerprint::Fingerprint::parse(row.fingerprint.as_str())
        .unwrap_or_else(|_| unreachable!("database fingerprint is valid"));
    let latest = database::queries::sentinel::latest_sightings(
        connection,
        std::slice::from_ref(&row.fingerprint),
        std::num::NonZeroU16::MIN,
    )
    .await?;
    let Some(latest) = latest.first() else { return Ok(()) };
    let sighting = Sighting {
        last_seen: row.last_seen,
        resolved: false,
        revision: Revision::for_sighting(latest.id, false),
    };
    send(
        connection,
        &TriageNotification { sightings: std::collections::BTreeMap::from([(fp, sighting)]) },
    )
    .await
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Presence {
    Active(time::OffsetDateTime),
    Absent,
}

#[derive(Debug, Clone)]
pub struct ConfirmedNotification {
    message: TriageNotification,
    observations: std::collections::BTreeMap<sentinel::fingerprint::Fingerprint, Presence>,
}

impl ConfirmedNotification {
    pub(super) async fn current(
        &self,
        connection: &mut database::WriteConnection<'_>,
    ) -> Result<
        std::collections::BTreeMap<sentinel::fingerprint::Fingerprint, Presence>,
        database::Error,
    > {
        let mut current = std::collections::BTreeMap::new();
        for (fp, row) in self.message.current_findings(connection).await? {
            if let Some(&presence) = self.observations.get(&fp) {
                if matches!(presence, Presence::Active(at) if *row.absent_sweeps > 0
                    && row.updated_at > at)
                {
                    continue;
                }
                if matches!(presence, Presence::Absent) && *row.absent_sweeps == 0 {
                    database::queries::sentinel::mark_alert_absent(connection, row).await?;
                }
                current.insert(fp, presence);
            }
        }
        Ok(current)
    }
}

pub struct NotificationFindings {
    pub active: Vec<sentinel::finding::Finding>,
    pub tracked: Vec<sentinel::triage::TrackedFinding>,
    pub suggested: Vec<sentinel::budget::Suggested>,
    pub confirmed: ConfirmedNotification,
}

pub async fn load(
    pool: &database::Pool,
    message: TriageNotification,
    mut polled: std::collections::BTreeMap<
        sentinel::fingerprint::Fingerprint,
        sentinel::finding::Finding,
    >,
    observed_at: time::OffsetDateTime,
) -> Result<NotificationFindings, Box<dyn std::error::Error + Send + Sync>> {
    let queued = message.clone();
    let (rows, waiting, suggested, pasts) = pool
        .read(async move |connection| {
            let rows = queued.current_findings(connection).await?;
            let keys: Vec<_> = rows.iter().map(|(_, row)| row.fingerprint.clone()).collect();
            let waiting: std::collections::BTreeMap<_, _> =
                database::queries::sentinel::waiting_suggestions_for(connection, &keys)
                    .await?
                    .into_iter()
                    .filter_map(|row| {
                        Some((row.fingerprint, crate::sentinel::suggestion_kind(row.kind)?))
                    })
                    .collect();
            let now = connection.now().get();
            let (suggested, _) =
                crate::sentinel::suggestions::suggested_since_yesterday(connection, now).await?;
            let pasts = crate::inbox::past::Pasts::load(connection, &keys).await?;
            Ok((rows, waiting, suggested, pasts))
        })
        .await?;
    let mut observations = std::collections::BTreeMap::new();
    let mut active = Vec::new();
    let mut tracked = Vec::new();
    for (fp, row) in rows {
        let probe = sentinel::config::ProbeName::parse(row.probe.as_str())
            .map_err(|error| format!("invalid probe for {fp}: {error}"))?;
        let presence = if matches!(message.sightings[&fp].revision, Revision::Refresh(_)) {
            if let Some(finding) = polled.remove(&fp) {
                active.push(finding);
                Presence::Active(observed_at.max(row.last_seen))
            } else {
                Presence::Absent
            }
        } else if *row.absent_sweeps == 0 {
            active.push(crate::sentinel::reconstruct_finding(&row).map_err(|error| {
                format!("could not reconstruct Sentinel finding {fp}: {error}")
            })?);
            Presence::Active(row.last_seen)
        } else {
            Presence::Absent
        };
        tracked.push(sentinel::triage::TrackedFinding {
            fingerprint: fp,
            probe,
            subject: sentinel::finding::Subject::from_label(Some(row.subject.as_str())),
            severity: crate::sentinel::from_db_severity(row.severity),
            title: row.title.as_str().to_owned(),
            last_seen: row.last_seen,
            absent_sweeps: u32::try_from(*row.absent_sweeps)
                .unwrap_or_else(|_| unreachable!("non-negative count fits in u32")),
            quiet_notified_at: row.quiet_notified_at,
            mute_reason: row.mute_reason.as_ref().map(|reason| (**reason).to_owned()),
            snoozed_until: row.snoozed_until,
            waiting: waiting.get(&row.fingerprint).copied(),
            past: pasts.of(&row.fingerprint),
        });
        observations.insert(fp, presence);
    }
    let confirmed = ConfirmedNotification { message, observations };
    Ok(NotificationFindings { active, tracked, suggested, confirmed })
}
