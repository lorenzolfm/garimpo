pub const LIST_LIMIT_DEFAULT: u16 = database::queries::sentinel::LIST_LIMIT_DEFAULT;
pub const LIST_LIMIT_MAX: u16 = database::queries::sentinel::LIST_LIMIT_MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SentinelGithubWrite {
    action_id: database::types::SentinelActionId,
}

impl SentinelGithubWrite {
    #[must_use]
    pub const fn new(action_id: database::types::SentinelActionId) -> Self {
        Self { action_id }
    }

    #[must_use]
    pub const fn action_id(self) -> database::types::SentinelActionId {
        self.action_id
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SentinelGithubWriteWire {
    action_id: i64,
}

impl serde::Serialize for SentinelGithubWrite {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let wire = SentinelGithubWriteWire { action_id: *self.action_id };
        serde::Serialize::serialize(&wire, serializer)
    }
}

impl<'de> serde::Deserialize<'de> for SentinelGithubWrite {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = <SentinelGithubWriteWire as serde::Deserialize>::deserialize(deserializer)?;
        let action_id = database::types::SentinelActionId::try_from(wire.action_id)
            .map_err(|error| serde::de::Error::custom(format!("action_id: {error}")))?;
        Ok(Self { action_id })
    }
}

impl crate::outbox::Message for SentinelGithubWrite {
    const ADDRESS: crate::outbox::Address = crate::outbox::Address::new("sentinel-github-write");
    const KIND: crate::outbox::Kind = crate::outbox::Kind::Lasting;
    const CONCURRENCY: crate::outbox::Concurrency = crate::outbox::Concurrency::Serial;
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SentinelWritePayload {
    Open { repo: String, title: String, body: String, labels: Vec<String> },
    Comment { repo: String, number: u64, body: String },
    Reopen { repo: String, number: u64, body: String },
    Quiet { repo: String, number: u64, body: String, close: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweepSummary {
    pub findings_observed: u32,
    pub probe_failures: u32,
    pub tally: sentinel::triage::Tally,
    pub actions: Vec<database::queries::sentinel::SentinelAction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweepError(String);

impl SweepError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for SweepError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SweepError {}

pub trait SweepRunner: Send + Sync + 'static {
    fn sweep_now<'a>(
        &'a self,
        pool: &'a database::Pool,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<SweepSummary, SweepError>> + Send + 'a>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingDetail {
    pub finding: database::queries::sentinel::SentinelFinding,
    pub sightings: Vec<database::queries::sentinel::SentinelSighting>,
    pub actions: Vec<database::queries::sentinel::SentinelAction>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListFindingsOutcome {
    Listed(Vec<database::queries::sentinel::SentinelFinding>),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetFindingOutcome {
    Found(Box<FindingDetail>),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileIssueOutcome {
    Queued {
        finding: Box<database::queries::sentinel::SentinelFinding>,
        action: database::queries::sentinel::SentinelAction,
    },
    AlreadyQueued {
        finding: Box<database::queries::sentinel::SentinelFinding>,
        action: database::queries::sentinel::SentinelAction,
    },
    AlreadyOpen(Box<database::queries::sentinel::SentinelFinding>),
    Muted(Box<database::queries::sentinel::SentinelFinding>),
    CorruptEvidence(String),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MuteOutcome {
    Muted {
        finding: Box<database::queries::sentinel::SentinelFinding>,
        action: Box<database::queries::sentinel::SentinelAction>,
    },
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadWriteJobOutcome {
    Ready {
        action: Box<database::queries::sentinel::SentinelAction>,
        finding: Box<database::queries::sentinel::SentinelFinding>,
        payload: Box<SentinelWritePayload>,
    },
    AlreadyCompleted,
    NotFound,
    InvalidPayload(String),
}

#[derive(Debug, Clone)]
pub enum PlannedActiveDecision {
    Open { payload: SentinelWritePayload },
    Comment { entry: sentinel::ledger::LedgerEntry, payload: SentinelWritePayload },
    Reopen { entry: sentinel::ledger::LedgerEntry, payload: SentinelWritePayload },
    Keep { entry: sentinel::ledger::LedgerEntry },
    Held { hold: sentinel::triage::Hold, entry: Option<sentinel::ledger::LedgerEntry> },
}

#[derive(Debug, Clone)]
pub struct PlannedActiveItem {
    pub finding: sentinel::finding::Finding,
    pub decision: PlannedActiveDecision,
}

#[derive(Debug, Clone)]
pub enum PlannedQuietDecision {
    Quiet { entry: Box<sentinel::ledger::LedgerEntry>, payload: Box<SentinelWritePayload> },
    Held { hold: sentinel::triage::Hold },
}

#[derive(Debug, Clone)]
pub struct PlannedQuietItem {
    pub fingerprint: sentinel::fingerprint::Fingerprint,
    pub decision: PlannedQuietDecision,
}

#[derive(Debug, Clone)]
pub struct CommitSweepInput {
    pub ledger: Vec<sentinel::ledger::LedgerEntry>,
    pub active_items: Vec<PlannedActiveItem>,
    pub quiet_items: Vec<PlannedQuietItem>,
    pub failed_probes: Vec<sentinel::config::ProbeName>,
}

#[must_use]
pub const fn to_db_severity(
    severity: sentinel::finding::Severity,
) -> database::types::sentinel::SentinelSeverity {
    match severity {
        sentinel::finding::Severity::Info => database::types::sentinel::SentinelSeverity::Info,
        sentinel::finding::Severity::Warning => {
            database::types::sentinel::SentinelSeverity::Warning
        },
        sentinel::finding::Severity::Critical => {
            database::types::sentinel::SentinelSeverity::Critical
        },
    }
}

#[must_use]
pub const fn from_db_severity(
    severity: database::types::sentinel::SentinelSeverity,
) -> sentinel::finding::Severity {
    match severity {
        database::types::sentinel::SentinelSeverity::Info => sentinel::finding::Severity::Info,
        database::types::sentinel::SentinelSeverity::Warning => {
            sentinel::finding::Severity::Warning
        },
        database::types::sentinel::SentinelSeverity::Critical => {
            sentinel::finding::Severity::Critical
        },
    }
}

#[must_use]
pub const fn to_db_kind(
    kind: sentinel::finding::ProbeKind,
) -> database::types::sentinel::SentinelProbeKind {
    match kind {
        sentinel::finding::ProbeKind::Metric => {
            database::types::sentinel::SentinelProbeKind::Metric
        },
        sentinel::finding::ProbeKind::Logs => database::types::sentinel::SentinelProbeKind::Logs,
        sentinel::finding::ProbeKind::Alert => database::types::sentinel::SentinelProbeKind::Alert,
    }
}

#[must_use]
pub const fn from_db_kind(
    kind: database::types::sentinel::SentinelProbeKind,
) -> sentinel::finding::ProbeKind {
    match kind {
        database::types::sentinel::SentinelProbeKind::Metric => {
            sentinel::finding::ProbeKind::Metric
        },
        database::types::sentinel::SentinelProbeKind::Logs => sentinel::finding::ProbeKind::Logs,
        database::types::sentinel::SentinelProbeKind::Alert => sentinel::finding::ProbeKind::Alert,
    }
}

fn db_fingerprint(
    fingerprint: sentinel::fingerprint::Fingerprint,
) -> database::types::sentinel::SentinelFingerprint {
    database::types::sentinel::SentinelFingerprint::parse(fingerprint.to_string())
        .unwrap_or_else(|error| unreachable!("sentinel Fingerprint is always valid: {error}"))
}

fn db_probe_name(
    probe: &sentinel::config::ProbeName,
) -> database::types::sentinel::SentinelProbeName {
    database::types::sentinel::SentinelProbeName::parse(probe.as_str().to_owned())
        .unwrap_or_else(|error| unreachable!("sentinel ProbeName is always valid: {error}"))
}

fn db_subject(subject: &sentinel::finding::Subject) -> database::types::sentinel::SentinelSubject {
    database::types::sentinel::SentinelSubject::parse(subject.as_str().to_owned())
        .unwrap_or_else(|error| unreachable!("sentinel Subject is always valid: {error}"))
}

fn db_title(title: &str) -> database::types::sentinel::SentinelTitle {
    let cleaned = sentinel::finding::one_line(title, sentinel::finding::TITLE_MAX_CHARS);
    let text = if cleaned.is_empty() { "sentinel finding".to_owned() } else { cleaned };
    database::types::sentinel::SentinelTitle::parse(text)
        .unwrap_or_else(|error| unreachable!("cleaned sentinel title is always valid: {error}"))
}

fn db_repo(repo: &sentinel::config::Repo) -> database::types::sentinel::SentinelRepo {
    database::types::sentinel::SentinelRepo::parse(repo.to_string())
        .unwrap_or_else(|error| unreachable!("sentinel Repo is always valid: {error}"))
}

fn db_issue_number(number: u64) -> Option<database::types::PositiveBigint> {
    let signed = i64::try_from(number).ok()?;
    database::types::PositiveBigint::try_from(signed).ok()
}

fn non_empty(text: &str) -> Option<database::types::NonEmptyText> {
    let trimmed = text.replace('\0', "\u{FFFD}");
    database::types::NonEmptyText::try_from(trimmed).ok()
}

fn to_tracked(
    row: &database::queries::sentinel::SentinelFinding,
) -> Option<sentinel::triage::TrackedFinding> {
    let fingerprint = sentinel::fingerprint::Fingerprint::parse(row.fingerprint.as_str()).ok()?;
    let probe = sentinel::config::ProbeName::parse(row.probe.as_str()).ok()?;
    let subject = sentinel::finding::Subject::from_label(Some(row.subject.as_str()));
    let absent_sweeps = u32::try_from(*row.absent_sweeps).unwrap_or(0);
    let mute_reason = if row.state == database::types::sentinel::SentinelFindingState::Muted {
        row.mute_reason.as_ref().map(|reason| (**reason).to_owned())
    } else {
        None
    };
    Some(sentinel::triage::TrackedFinding {
        fingerprint,
        probe,
        subject,
        severity: from_db_severity(row.severity),
        title: row.title.as_str().to_owned(),
        last_seen: row.last_seen,
        absent_sweeps,
        quiet_notified_at: row.quiet_notified_at,
        mute_reason,
    })
}

fn reconstruct_finding(
    row: &database::queries::sentinel::SentinelFinding,
) -> Result<sentinel::finding::Finding, String> {
    let fingerprint = sentinel::fingerprint::Fingerprint::parse(row.fingerprint.as_str())
        .map_err(|error| format!("fingerprint: {error}"))?;
    let probe = sentinel::config::ProbeName::parse(row.probe.as_str())
        .map_err(|error| format!("probe: {error}"))?;
    let subject = sentinel::finding::Subject::from_label(Some(row.subject.as_str()));
    let evidence: sentinel::finding::Evidence =
        serde_json::from_value(row.evidence_json.clone())
            .map_err(|error| format!("evidence_json: {error}"))?;
    Ok(sentinel::finding::Finding::from_parts(
        fingerprint,
        probe,
        from_db_kind(row.kind),
        subject,
        from_db_severity(row.severity),
        row.title.as_str(),
        row.runbook.as_ref().map(|text| (**text).to_owned()),
        evidence,
    ))
}

#[must_use]
pub fn explore_links_for_finding(
    row: &database::queries::sentinel::SentinelFinding,
    grafana_url: Option<&sentinel::config::GrafanaUrl>,
) -> Vec<sentinel::render::Link> {
    let Ok(evidence) =
        serde_json::from_value::<sentinel::finding::Evidence>(row.evidence_json.clone())
    else {
        return Vec::new();
    };
    sentinel::render::explore_links(&evidence, grafana_url, row.last_seen)
}

pub async fn load_tracked_findings(
    pool: &database::Pool,
) -> Result<(time::OffsetDateTime, Vec<sentinel::triage::TrackedFinding>), database::Error> {
    let (now, rows) = pool
        .read(async move |connection| {
            let now = connection.now().get();
            let rows = database::queries::sentinel::list_tracked_findings(connection).await?;
            Ok((now, rows))
        })
        .await?;
    Ok((now, rows.iter().filter_map(to_tracked).collect()))
}

pub async fn list_findings(
    pool: &database::Pool,
    filter: database::queries::sentinel::ListFindingsFilter,
    limit: std::num::NonZeroU16,
) -> Result<ListFindingsOutcome, database::Error> {
    let rows = pool
        .read(async move |connection| {
            database::queries::sentinel::list_findings(connection, filter, limit).await
        })
        .await?;
    Ok(ListFindingsOutcome::Listed(rows))
}

pub async fn get_finding(
    pool: &database::Pool,
    fingerprint: database::types::sentinel::SentinelFingerprint,
) -> Result<GetFindingOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(finding) =
            database::queries::sentinel::get_finding(connection, &fingerprint).await?
        else {
            return Ok(GetFindingOutcome::NotFound);
        };
        let sightings =
            database::queries::sentinel::list_sightings_for_finding(connection, &fingerprint)
                .await?;
        let actions =
            database::queries::sentinel::list_actions_for_finding(connection, &fingerprint).await?;
        Ok(GetFindingOutcome::Found(Box::new(FindingDetail { finding, sightings, actions })))
    })
    .await
}

pub async fn mute_finding(
    pool: &database::Pool,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    reason: database::types::NonEmptyText,
) -> Result<MuteOutcome, database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        let Some(existing) =
            database::queries::sentinel::get_finding_for_update(connection, &fingerprint).await?
        else {
            return Ok(MuteOutcome::NotFound);
        };
        let Some(finding) =
            database::queries::sentinel::mute_finding(connection, &fingerprint, &reason, now)
                .await?
        else {
            return Ok(MuteOutcome::NotFound);
        };
        let action = database::queries::sentinel::insert_action(
            connection,
            &database::queries::sentinel::NewSentinelAction {
                fingerprint: finding.fingerprint.clone(),
                kind: database::types::sentinel::SentinelActionKind::Mute,
                status: database::types::sentinel::SentinelActionStatus::Recorded,
                reason: Some(reason.clone()),
                issue_repo: existing.issue_repo,
                issue_number: existing.issue_number,
                issue_url: existing.issue_url,
                payload_json: None,
                created_at: now,
                completed_at: Some(now),
            },
        )
        .await?;
        Ok(MuteOutcome::Muted { finding: Box::new(finding), action: Box::new(action) })
    })
    .await
}

pub async fn file_issue(
    pool: &database::Pool,
    config: std::sync::Arc<sentinel::config::Config>,
    fingerprint: database::types::sentinel::SentinelFingerprint,
) -> Result<FileIssueOutcome, database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        let Some(finding) =
            database::queries::sentinel::get_finding_for_update(connection, &fingerprint).await?
        else {
            return Ok(FileIssueOutcome::NotFound);
        };
        match finding.state {
            database::types::sentinel::SentinelFindingState::Open
            | database::types::sentinel::SentinelFindingState::Quiet => {
                return Ok(FileIssueOutcome::AlreadyOpen(Box::new(finding)));
            },
            database::types::sentinel::SentinelFindingState::Muted
            | database::types::sentinel::SentinelFindingState::ClosedNotPlanned => {
                return Ok(FileIssueOutcome::Muted(Box::new(finding)));
            },
            database::types::sentinel::SentinelFindingState::Held
            | database::types::sentinel::SentinelFindingState::ClosedCompleted => {},
        }
        if let Some(pending) =
            database::queries::sentinel::find_pending_file_action(connection, &fingerprint).await?
        {
            return Ok(FileIssueOutcome::AlreadyQueued {
                finding: Box::new(finding),
                action: pending,
            });
        }
        let reconstructed = match reconstruct_finding(&finding) {
            Ok(reconstructed) => reconstructed,
            Err(error) => return Ok(FileIssueOutcome::CorruptEvidence(error)),
        };
        let (payload, issue_repo, issue_number, issue_url) = if finding.state
            == database::types::sentinel::SentinelFindingState::ClosedCompleted
            && let (Some(repo_col), Some(number_col), Some(url_col)) =
                (finding.issue_repo.as_ref(), finding.issue_number, finding.issue_url.as_ref())
            && let Ok(parsed_repo) = sentinel::config::Repo::parse(repo_col.as_str())
            && let Ok(number_u64) = u64::try_from(*number_col)
        {
            let evidence = config.evidence_for_repo(&parsed_repo);
            let context = sentinel::render::Context {
                grafana_url: config.policy().grafana_url(),
                evidence,
                now,
            };
            let body = sentinel::render::regression_comment(&reconstructed, context);
            (
                SentinelWritePayload::Reopen {
                    repo: repo_col.as_str().to_owned(),
                    number: number_u64,
                    body,
                },
                Some(repo_col.clone()),
                Some(number_col),
                Some(url_col.clone()),
            )
        } else {
            let route = config.route_for(reconstructed.subject());
            let evidence = config.evidence_for_repo(route.repo);
            let context = sentinel::render::Context {
                grafana_url: config.policy().grafana_url(),
                evidence,
                now,
            };
            let draft = sentinel::render::issue(&reconstructed, route, context);
            (
                SentinelWritePayload::Open {
                    repo: route.repo.to_string(),
                    title: draft.title,
                    body: draft.body,
                    labels: draft.labels,
                },
                None,
                None,
                None,
            )
        };
        let payload_json = serde_json::to_value(&payload).unwrap_or_else(|error| {
            unreachable!("SentinelWritePayload always serializes: {error}")
        });
        let action = database::queries::sentinel::insert_action(
            connection,
            &database::queries::sentinel::NewSentinelAction {
                fingerprint: finding.fingerprint.clone(),
                kind: database::types::sentinel::SentinelActionKind::FileIssue,
                status: database::types::sentinel::SentinelActionStatus::Enqueued,
                reason: None,
                issue_repo,
                issue_number,
                issue_url,
                payload_json: Some(payload_json),
                created_at: now,
                completed_at: None,
            },
        )
        .await?;
        let outgoing = crate::outbox::Outgoing::new(&SentinelGithubWrite::new(action.id))
            .unwrap_or_else(|error| {
                unreachable!("SentinelGithubWrite is a tiny JSON payload: {error}")
            });
        crate::outbox::send(connection, &outgoing).await?;
        Ok(FileIssueOutcome::Queued { finding: Box::new(finding), action })
    })
    .await
}

pub async fn commit_sweep(
    pool: &database::Pool,
    input: CommitSweepInput,
) -> Result<Vec<database::queries::sentinel::SentinelAction>, database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        let mut best_ledger: std::collections::BTreeMap<
            sentinel::fingerprint::Fingerprint,
            &sentinel::ledger::LedgerEntry,
        > = std::collections::BTreeMap::new();
        for entry in &input.ledger {
            let fp = entry.fingerprint();
            if let Some(best) = sentinel::ledger::best(&input.ledger, fp) {
                best_ledger.entry(fp).or_insert(best);
            }
        }
        for entry in best_ledger.values() {
            let Some(number) = db_issue_number(entry.number()) else {
                continue;
            };
            let Some(url) = non_empty(entry.url()) else {
                continue;
            };
            let state = match entry.state() {
                sentinel::ledger::IssueState::Open => {
                    database::types::sentinel::SentinelFindingState::Open
                },
                sentinel::ledger::IssueState::ClosedCompleted => {
                    database::types::sentinel::SentinelFindingState::ClosedCompleted
                },
                sentinel::ledger::IssueState::ClosedNotPlanned => {
                    database::types::sentinel::SentinelFindingState::ClosedNotPlanned
                },
            };
            let sync = database::queries::sentinel::SyncGithubIssue {
                fingerprint: db_fingerprint(entry.fingerprint()),
                repo: db_repo(entry.repo()),
                number,
                url,
                state,
                created_at: entry.created_at(),
                updated_at: entry.updated_at(),
            };
            drop(database::queries::sentinel::sync_github_issue(connection, &sync, now).await?);
        }

        let mut seen_fingerprints = Vec::with_capacity(input.active_items.len());
        let mut actions = Vec::with_capacity(input.active_items.len() + input.quiet_items.len());
        for item in &input.active_items {
            let fp = db_fingerprint(item.finding.fingerprint());
            seen_fingerprints.push(fp.clone());
            let existing =
                database::queries::sentinel::get_finding_for_update(connection, &fp).await?;
            let ledger_entry = best_ledger.get(&item.finding.fingerprint()).copied();
            let (issue_repo, issue_number, issue_url, issue_created_at, issue_updated_at) =
                if let Some(entry) = ledger_entry {
                    (
                        Some(db_repo(entry.repo())),
                        db_issue_number(entry.number()),
                        non_empty(entry.url()),
                        Some(entry.created_at()),
                        Some(entry.updated_at()),
                    )
                } else if let Some(ref row) = existing {
                    (
                        row.issue_repo.clone(),
                        row.issue_number,
                        row.issue_url.clone(),
                        row.issue_created_at,
                        row.issue_updated_at,
                    )
                } else {
                    (None, None, None, None, None)
                };
            let existing_mute_reason = existing.as_ref().and_then(|row| row.mute_reason.clone());
            let existing_is_muted = existing.as_ref().is_some_and(|row| {
                row.state == database::types::sentinel::SentinelFindingState::Muted
            });
            let (state, hold_reason, mute_reason) = match ledger_entry
                .map(sentinel::ledger::LedgerEntry::state)
            {
                Some(sentinel::ledger::IssueState::ClosedNotPlanned) => (
                    database::types::sentinel::SentinelFindingState::ClosedNotPlanned,
                    None,
                    existing_mute_reason,
                ),
                Some(sentinel::ledger::IssueState::ClosedCompleted) => (
                    database::types::sentinel::SentinelFindingState::ClosedCompleted,
                    match &item.decision {
                        PlannedActiveDecision::Held { hold, .. } => non_empty(&hold.to_string()),
                        _ => None,
                    },
                    existing_mute_reason,
                ),
                Some(sentinel::ledger::IssueState::Open) => {
                    if existing_is_muted && existing_mute_reason.is_some() {
                        (
                            database::types::sentinel::SentinelFindingState::Muted,
                            None,
                            existing_mute_reason,
                        )
                    } else {
                        (
                            database::types::sentinel::SentinelFindingState::Open,
                            None,
                            existing_mute_reason,
                        )
                    }
                },
                None => {
                    if existing_is_muted && existing_mute_reason.is_some() {
                        (
                            database::types::sentinel::SentinelFindingState::Muted,
                            None,
                            existing_mute_reason,
                        )
                    } else {
                        let hold_text = match &item.decision {
                            PlannedActiveDecision::Held { hold, .. } => {
                                non_empty(&hold.to_string())
                            },
                            _ => None,
                        };
                        (
                            database::types::sentinel::SentinelFindingState::Held,
                            hold_text,
                            existing_mute_reason,
                        )
                    }
                },
            };
            let evidence_json = serde_json::to_value(item.finding.evidence())
                .unwrap_or_else(|error| unreachable!("Evidence always serializes: {error}"));
            let title = db_title(item.finding.title());
            let severity = to_db_severity(item.finding.severity());
            let upsert = database::queries::sentinel::UpsertObservedFinding {
                fingerprint: fp.clone(),
                probe: db_probe_name(item.finding.probe()),
                kind: to_db_kind(item.finding.kind()),
                subject: db_subject(item.finding.subject()),
                severity,
                title: title.clone(),
                state,
                issue_repo: issue_repo.clone(),
                issue_number,
                issue_url: issue_url.clone(),
                issue_created_at,
                issue_updated_at,
                hold_reason,
                mute_reason,
                runbook: item.finding.runbook().and_then(non_empty),
                evidence_json: evidence_json.clone(),
                seen_at: now,
            };
            drop(database::queries::sentinel::upsert_observed_finding(connection, &upsert).await?);
            drop(
                database::queries::sentinel::insert_sighting_bounded(
                    connection,
                    &fp,
                    now,
                    severity,
                    &title,
                    &evidence_json,
                )
                .await?,
            );

            let action = match &item.decision {
                PlannedActiveDecision::Open { payload } => {
                    if let Some(pending) =
                        database::queries::sentinel::find_pending_file_action(connection, &fp)
                            .await?
                    {
                        pending
                    } else {
                        let payload_json = serde_json::to_value(payload).unwrap_or_else(|error| {
                            unreachable!("SentinelWritePayload always serializes: {error}")
                        });
                        let created = database::queries::sentinel::insert_action(
                            connection,
                            &database::queries::sentinel::NewSentinelAction {
                                fingerprint: fp.clone(),
                                kind: database::types::sentinel::SentinelActionKind::Open,
                                status: database::types::sentinel::SentinelActionStatus::Enqueued,
                                reason: None,
                                issue_repo: None,
                                issue_number: None,
                                issue_url: None,
                                payload_json: Some(payload_json),
                                created_at: now,
                                completed_at: None,
                            },
                        )
                        .await?;
                        let outgoing =
                            crate::outbox::Outgoing::new(&SentinelGithubWrite::new(created.id))
                                .unwrap_or_else(|error| {
                                    unreachable!(
                                        "SentinelGithubWrite is a tiny JSON payload: {error}"
                                    )
                                });
                        crate::outbox::send(connection, &outgoing).await?;
                        created
                    }
                },
                PlannedActiveDecision::Comment { entry, payload } => {
                    let payload_json = serde_json::to_value(payload).unwrap_or_else(|error| {
                        unreachable!("SentinelWritePayload always serializes: {error}")
                    });
                    let created = database::queries::sentinel::insert_action(
                        connection,
                        &database::queries::sentinel::NewSentinelAction {
                            fingerprint: fp.clone(),
                            kind: database::types::sentinel::SentinelActionKind::Comment,
                            status: database::types::sentinel::SentinelActionStatus::Enqueued,
                            reason: None,
                            issue_repo: Some(db_repo(entry.repo())),
                            issue_number: db_issue_number(entry.number()),
                            issue_url: non_empty(entry.url()),
                            payload_json: Some(payload_json),
                            created_at: now,
                            completed_at: None,
                        },
                    )
                    .await?;
                    let outgoing =
                        crate::outbox::Outgoing::new(&SentinelGithubWrite::new(created.id))
                            .unwrap_or_else(|error| {
                                unreachable!("SentinelGithubWrite is a tiny JSON payload: {error}")
                            });
                    crate::outbox::send(connection, &outgoing).await?;
                    created
                },
                PlannedActiveDecision::Reopen { entry, payload } => {
                    let payload_json = serde_json::to_value(payload).unwrap_or_else(|error| {
                        unreachable!("SentinelWritePayload always serializes: {error}")
                    });
                    let created = database::queries::sentinel::insert_action(
                        connection,
                        &database::queries::sentinel::NewSentinelAction {
                            fingerprint: fp.clone(),
                            kind: database::types::sentinel::SentinelActionKind::Reopen,
                            status: database::types::sentinel::SentinelActionStatus::Enqueued,
                            reason: None,
                            issue_repo: Some(db_repo(entry.repo())),
                            issue_number: db_issue_number(entry.number()),
                            issue_url: non_empty(entry.url()),
                            payload_json: Some(payload_json),
                            created_at: now,
                            completed_at: None,
                        },
                    )
                    .await?;
                    let outgoing =
                        crate::outbox::Outgoing::new(&SentinelGithubWrite::new(created.id))
                            .unwrap_or_else(|error| {
                                unreachable!("SentinelGithubWrite is a tiny JSON payload: {error}")
                            });
                    crate::outbox::send(connection, &outgoing).await?;
                    created
                },
                PlannedActiveDecision::Keep { entry } => {
                    database::queries::sentinel::insert_action(
                        connection,
                        &database::queries::sentinel::NewSentinelAction {
                            fingerprint: fp.clone(),
                            kind: database::types::sentinel::SentinelActionKind::Keep,
                            status: database::types::sentinel::SentinelActionStatus::Recorded,
                            reason: None,
                            issue_repo: Some(db_repo(entry.repo())),
                            issue_number: db_issue_number(entry.number()),
                            issue_url: non_empty(entry.url()),
                            payload_json: None,
                            created_at: now,
                            completed_at: Some(now),
                        },
                    )
                    .await?
                },
                PlannedActiveDecision::Held { hold, entry } => {
                    let reason = non_empty(&hold.to_string())
                        .unwrap_or_else(|| unreachable!("Hold display is never empty"));
                    let (repo, number, url) = match entry {
                        Some(entry) => (
                            Some(db_repo(entry.repo())),
                            db_issue_number(entry.number()),
                            non_empty(entry.url()),
                        ),
                        None => (None, None, None),
                    };
                    database::queries::sentinel::insert_action(
                        connection,
                        &database::queries::sentinel::NewSentinelAction {
                            fingerprint: fp.clone(),
                            kind: database::types::sentinel::SentinelActionKind::Hold,
                            status: database::types::sentinel::SentinelActionStatus::Recorded,
                            reason: Some(reason),
                            issue_repo: repo,
                            issue_number: number,
                            issue_url: url,
                            payload_json: None,
                            created_at: now,
                            completed_at: Some(now),
                        },
                    )
                    .await?
                },
            };
            actions.push(action);
        }

        let failed_probes: Vec<database::types::sentinel::SentinelProbeName> =
            input.failed_probes.iter().map(db_probe_name).collect();
        database::queries::sentinel::increment_absent_sweeps(
            connection,
            &seen_fingerprints,
            &failed_probes,
            now,
        )
        .await?;

        for quiet in &input.quiet_items {
            let fp = db_fingerprint(quiet.fingerprint);
            let action = match &quiet.decision {
                PlannedQuietDecision::Quiet { entry, payload } => {
                    let payload_json = serde_json::to_value(payload).unwrap_or_else(|error| {
                        unreachable!("SentinelWritePayload always serializes: {error}")
                    });
                    let created = database::queries::sentinel::insert_action(
                        connection,
                        &database::queries::sentinel::NewSentinelAction {
                            fingerprint: fp,
                            kind: database::types::sentinel::SentinelActionKind::Quiet,
                            status: database::types::sentinel::SentinelActionStatus::Enqueued,
                            reason: None,
                            issue_repo: Some(db_repo(entry.repo())),
                            issue_number: db_issue_number(entry.number()),
                            issue_url: non_empty(entry.url()),
                            payload_json: Some(payload_json),
                            created_at: now,
                            completed_at: None,
                        },
                    )
                    .await?;
                    let outgoing =
                        crate::outbox::Outgoing::new(&SentinelGithubWrite::new(created.id))
                            .unwrap_or_else(|error| {
                                unreachable!("SentinelGithubWrite is a tiny JSON payload: {error}")
                            });
                    crate::outbox::send(connection, &outgoing).await?;
                    created
                },
                PlannedQuietDecision::Held { hold } => {
                    let reason = non_empty(&hold.to_string())
                        .unwrap_or_else(|| unreachable!("Hold display is never empty"));
                    database::queries::sentinel::insert_action(
                        connection,
                        &database::queries::sentinel::NewSentinelAction {
                            fingerprint: fp,
                            kind: database::types::sentinel::SentinelActionKind::Hold,
                            status: database::types::sentinel::SentinelActionStatus::Recorded,
                            reason: Some(reason),
                            issue_repo: None,
                            issue_number: None,
                            issue_url: None,
                            payload_json: None,
                            created_at: now,
                            completed_at: Some(now),
                        },
                    )
                    .await?
                },
            };
            actions.push(action);
        }

        Ok(actions)
    })
    .await
}

pub async fn load_github_write_job(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
) -> Result<LoadWriteJobOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(action) = database::queries::sentinel::get_action(connection, action_id).await?
        else {
            return Ok(LoadWriteJobOutcome::NotFound);
        };
        if action.status == database::types::sentinel::SentinelActionStatus::Succeeded
            || action.status == database::types::sentinel::SentinelActionStatus::Failed
        {
            return Ok(LoadWriteJobOutcome::AlreadyCompleted);
        }
        let Some(raw_payload) = action.payload_json.clone() else {
            return Ok(LoadWriteJobOutcome::InvalidPayload("missing payload_json".to_owned()));
        };
        let payload: SentinelWritePayload = match serde_json::from_value(raw_payload) {
            Ok(payload) => payload,
            Err(error) => {
                return Ok(LoadWriteJobOutcome::InvalidPayload(format!(
                    "invalid payload: {error}"
                )));
            },
        };
        let Some(finding) =
            database::queries::sentinel::get_finding(connection, &action.fingerprint).await?
        else {
            return Ok(LoadWriteJobOutcome::NotFound);
        };
        Ok(LoadWriteJobOutcome::Ready {
            action: Box::new(action),
            finding: Box::new(finding),
            payload: Box::new(payload),
        })
    })
    .await
}

pub async fn complete_github_open(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    repo: database::types::sentinel::SentinelRepo,
    number: database::types::PositiveBigint,
    url: database::types::NonEmptyText,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        drop(
            database::queries::sentinel::apply_github_open(
                connection,
                &fingerprint,
                &repo,
                number,
                &url,
                now,
            )
            .await?,
        );
        drop(
            database::queries::sentinel::mark_action_succeeded(
                connection,
                action_id,
                Some(&repo),
                Some(number),
                Some(&url),
                now,
            )
            .await?,
        );
        Ok(())
    })
    .await
}

pub async fn complete_github_comment(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    repo: database::types::sentinel::SentinelRepo,
    number: database::types::PositiveBigint,
    url: database::types::NonEmptyText,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        drop(
            database::queries::sentinel::apply_github_comment(connection, &fingerprint, now)
                .await?,
        );
        drop(
            database::queries::sentinel::mark_action_succeeded(
                connection,
                action_id,
                Some(&repo),
                Some(number),
                Some(&url),
                now,
            )
            .await?,
        );
        Ok(())
    })
    .await
}

pub async fn complete_github_reopen(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    repo: database::types::sentinel::SentinelRepo,
    number: database::types::PositiveBigint,
    url: database::types::NonEmptyText,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        drop(
            database::queries::sentinel::apply_github_reopen(connection, &fingerprint, now).await?,
        );
        drop(
            database::queries::sentinel::mark_action_succeeded(
                connection,
                action_id,
                Some(&repo),
                Some(number),
                Some(&url),
                now,
            )
            .await?,
        );
        Ok(())
    })
    .await
}

pub async fn complete_github_quiet(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    repo: database::types::sentinel::SentinelRepo,
    number: database::types::PositiveBigint,
    url: database::types::NonEmptyText,
    closed: bool,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        drop(
            database::queries::sentinel::apply_github_quiet(connection, &fingerprint, closed, now)
                .await?,
        );
        drop(
            database::queries::sentinel::mark_action_succeeded(
                connection,
                action_id,
                Some(&repo),
                Some(number),
                Some(&url),
                now,
            )
            .await?,
        );
        Ok(())
    })
    .await
}

pub async fn record_github_write_error(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    error_text: String,
    permanent: bool,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        drop(
            database::queries::sentinel::record_action_error(
                connection,
                action_id,
                &error_text,
                permanent,
                now,
            )
            .await?,
        );
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    #[test]
    fn sentinel_github_write_round_trips_and_rejects_non_positive_ids() {
        let id = database::types::SentinelActionId::try_from(42).unwrap();
        let message = crate::sentinel::SentinelGithubWrite::new(id);
        let json = serde_json::to_value(message).unwrap();
        let decoded: crate::sentinel::SentinelGithubWrite = serde_json::from_value(json).unwrap();
        assert_eq!(decoded.action_id(), id);

        let invalid = serde_json::from_value::<crate::sentinel::SentinelGithubWrite>(
            serde_json::json!({ "action_id": 0 }),
        );
        assert!(invalid.is_err());
    }
}
