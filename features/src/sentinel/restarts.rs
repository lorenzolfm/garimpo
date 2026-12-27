fn needs_someone(
    row: &database::queries::sentinel::SentinelFinding,
    now: time::OffsetDateTime,
) -> bool {
    let is_decided = match row.state {
        database::types::sentinel::SentinelFindingState::Held
        | database::types::sentinel::SentinelFindingState::ClosedCompleted => false,
        database::types::sentinel::SentinelFindingState::Open
        | database::types::sentinel::SentinelFindingState::Quiet
        | database::types::sentinel::SentinelFindingState::ClosedNotPlanned
        | database::types::sentinel::SentinelFindingState::Muted => true,
    };
    let is_snoozed = row.snoozed_until.is_some_and(|until| until > now);
    let is_muted =
        row.hold_reason.as_ref().is_some_and(|reason| sentinel::triage::Hold::says_muted(reason));
    !(is_decided || is_snoozed || is_muted)
}

pub async fn known(
    pool: &database::Pool,
    observed: &[sentinel::finding::Finding],
) -> Result<Vec<sentinel::restarts::Known>, database::Error> {
    let observed: Vec<_> = observed
        .iter()
        .filter(|finding| sentinel::restarts::is_restarting(finding))
        .map(|finding| crate::sentinel::db_fingerprint(finding.fingerprint()))
        .collect();
    pool.read(async move |connection| {
        let now = connection.now().get();
        let rows =
            database::queries::sentinel::metric_findings_to_settle(connection, &observed).await?;
        Ok(rows
            .iter()
            .filter_map(|row| {
                let finding = crate::sentinel::reconstruct_finding(row).inspect_err(|error| {
                    let fingerprint = &row.fingerprint;
                    tracing::error!(%fingerprint, %error, "the stored finding is unreadable");
                });
                let finding = finding.ok()?;
                sentinel::restarts::is_restarting(&finding).then(|| sentinel::restarts::Known {
                    finding,
                    active_since: row.active_since,
                    last_seen: row.last_seen,
                    is_stopped: row.stopped,
                    needs_someone: needs_someone(row, now),
                })
            })
            .collect())
    })
    .await
}

pub(super) async fn end(
    connection: &mut database::WriteConnection<'_>,
    over: &[sentinel::finding::Finding],
    started_at: time::OffsetDateTime,
) -> Result<(), database::Error> {
    let now = connection.now().get();
    for finding in over {
        let fingerprint = crate::sentinel::db_fingerprint(finding.fingerprint());
        let row = database::queries::sentinel::get_finding_for_update(connection, &fingerprint);
        let Some(row) = row.await?.filter(|row| row.last_seen <= started_at) else {
            continue;
        };
        if needs_someone(&row, now) {
            let evidence = serde_json::to_value(finding.evidence())
                .unwrap_or_else(|error| unreachable!("Evidence always serializes: {error}"));
            drop(database::queries::sentinel::stop_finding(connection, row, &evidence).await?);
        }
    }
    Ok(())
}
