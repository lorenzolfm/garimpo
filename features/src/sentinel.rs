pub mod observability;
pub mod signals;
pub mod webhook;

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

#[derive(Debug)]
pub enum SweepError {
    AlreadyRunning,
    TimedOut,
    Database(database::Error),
    Ledger(String),
}

impl std::fmt::Display for SweepError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning => formatter.write_str("a sentinel sweep is already running"),
            Self::TimedOut => formatter.write_str("sentinel sweep timed out"),
            Self::Database(error) => write!(formatter, "database: {error}"),
            Self::Ledger(message) => formatter.write_str(message),
        }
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
    Listed(database::queries::sentinel::FindingsPage),
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetFindingOutcome<Detail> {
    Found(Box<Detail>),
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
    pub last_seen: time::OffsetDateTime,
    pub fingerprint: sentinel::fingerprint::Fingerprint,
    pub decision: PlannedQuietDecision,
}

#[derive(Debug, Clone)]
pub struct CommitSweepInput {
    pub ledger_started_at: time::OffsetDateTime,
    pub max_opened_per_day: u32,
    pub ledger: Vec<sentinel::ledger::LedgerEntry>,
    pub active_items: Vec<PlannedActiveItem>,
    pub quiet_items: Vec<PlannedQuietItem>,
    pub coverage: Coverage,
}

#[derive(Debug, Clone)]
pub enum Coverage {
    Sweep { started_at: time::OffsetDateTime, failed_probes: Vec<sentinel::config::ProbeName> },
    Notification(webhook::ConfirmedNotification),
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
        sentinel::finding::ProbeKind::Failures => {
            database::types::sentinel::SentinelProbeKind::Failures
        },
        sentinel::finding::ProbeKind::Mutants => {
            database::types::sentinel::SentinelProbeKind::Mutants
        },
        sentinel::finding::ProbeKind::Crash => database::types::sentinel::SentinelProbeKind::Crash,
        sentinel::finding::ProbeKind::Traces => {
            database::types::sentinel::SentinelProbeKind::Traces
        },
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
        database::types::sentinel::SentinelProbeKind::Failures => {
            sentinel::finding::ProbeKind::Failures
        },
        database::types::sentinel::SentinelProbeKind::Mutants => {
            sentinel::finding::ProbeKind::Mutants
        },
        database::types::sentinel::SentinelProbeKind::Crash => sentinel::finding::ProbeKind::Crash,
        database::types::sentinel::SentinelProbeKind::Traces => {
            sentinel::finding::ProbeKind::Traces
        },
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

fn issue_ref_from_ledger(
    entry: &sentinel::ledger::LedgerEntry,
) -> Option<database::queries::sentinel::IssueRef> {
    let Some(number) = db_issue_number(entry.number()) else {
        tracing::warn!(
            repo = %entry.repo(),
            number = entry.number(),
            "skipping ledger entry with invalid issue number"
        );
        return None;
    };
    let Some(url) = non_empty(entry.url()) else {
        tracing::warn!(
            repo = %entry.repo(),
            number = entry.number(),
            "skipping ledger entry with empty issue URL"
        );
        return None;
    };
    Some(database::queries::sentinel::IssueRef { repo: db_repo(entry.repo()), number, url })
}

fn issue_link_from_ledger(
    entry: &sentinel::ledger::LedgerEntry,
) -> Option<database::queries::sentinel::IssueLink> {
    let reference = issue_ref_from_ledger(entry)?;
    Some(database::queries::sentinel::IssueLink {
        reference,
        created_at: entry.created_at(),
        updated_at: entry.updated_at(),
    })
}

fn to_tracked(
    row: &database::queries::sentinel::TrackedFindingRow,
) -> sentinel::triage::TrackedFinding {
    let fingerprint = sentinel::fingerprint::Fingerprint::parse(row.fingerprint.as_str())
        .unwrap_or_else(|error| {
            unreachable!("SentinelFingerprint matches sentinel::Fingerprint: {error}")
        });
    let probe = sentinel::config::ProbeName::parse(row.probe.as_str()).unwrap_or_else(|error| {
        unreachable!("SentinelProbeName matches sentinel::ProbeName: {error}")
    });
    let subject = sentinel::finding::Subject::from_label(Some(row.subject.as_str()));
    let absent_sweeps = u32::try_from(*row.absent_sweeps)
        .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits in u32"));
    let mute_reason = if row.state == database::types::sentinel::SentinelFindingState::Muted {
        row.mute_reason.as_ref().map(|reason| (**reason).to_owned())
    } else {
        None
    };
    sentinel::triage::TrackedFinding {
        fingerprint,
        probe,
        subject,
        severity: from_db_severity(row.severity),
        title: row.title.as_str().to_owned(),
        last_seen: row.last_seen,
        absent_sweeps,
        quiet_notified_at: row.quiet_notified_at,
        mute_reason,
    }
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
    let evidence =
        match serde_json::from_value::<sentinel::finding::Evidence>(row.evidence_json.clone()) {
            Ok(evidence) => evidence,
            Err(error) => {
                tracing::warn!(
                    fingerprint = row.fingerprint.as_str(),
                    %error,
                    "stored sentinel evidence_json failed to decode for explore links"
                );
                return Vec::new();
            },
        };
    sentinel::render::explore_links(&evidence, grafana_url, row.last_seen)
}

async fn delivery_is_live(
    connection: &mut database::ReadConnection<'_>,
    id: database::types::SentinelActionId,
) -> Result<bool, database::Error> {
    database::queries::outbox::has_live_with_field(
        connection,
        <SentinelGithubWrite as crate::outbox::Message>::ADDRESS,
        "action_id",
        &(*id).to_string(),
    )
    .await
}

async fn reconcile_pending_action(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    now: time::OffsetDateTime,
) -> Result<Option<database::queries::sentinel::SentinelAction>, database::Error> {
    let Some(pending) =
        database::queries::sentinel::find_pending_action(connection, fingerprint).await?
    else {
        return Ok(None);
    };
    if delivery_is_live(connection, pending.id).await? {
        return Ok(Some(pending));
    }
    tracing::warn!(
        fingerprint = fingerprint.as_str(),
        action_id = *pending.id,
        "reconciling sentinel action whose outbox delivery is no longer live"
    );
    let updated = database::queries::sentinel::record_action_error(
        connection,
        pending.id,
        "outbox delivery exhausted retries or was dropped",
        true,
        now,
    )
    .await?;
    assert!(updated.is_some(), "locked pending action vanished during reconciliation");
    Ok(None)
}

async fn record_action(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    kind: database::types::sentinel::SentinelActionKind,
    reason: Option<database::types::NonEmptyText>,
    issue: Option<database::queries::sentinel::IssueRef>,
    now: time::OffsetDateTime,
) -> Result<database::queries::sentinel::SentinelAction, database::Error> {
    database::queries::sentinel::insert_action(
        connection,
        &database::queries::sentinel::NewSentinelAction {
            fingerprint: fingerprint.clone(),
            kind,
            status: database::types::sentinel::SentinelActionStatus::Recorded,
            reason,
            issue,
            payload_json: None,
            created_at: now,
            completed_at: Some(now),
        },
    )
    .await
}

async fn enqueue_github_action(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    kind: database::types::sentinel::SentinelActionKind,
    issue: Option<database::queries::sentinel::IssueRef>,
    payload: &SentinelWritePayload,
    now: time::OffsetDateTime,
) -> Result<database::queries::sentinel::SentinelAction, database::Error> {
    let payload_json = serde_json::to_value(payload)
        .unwrap_or_else(|error| unreachable!("SentinelWritePayload always serializes: {error}"));
    let created = database::queries::sentinel::insert_action(
        connection,
        &database::queries::sentinel::NewSentinelAction {
            fingerprint: fingerprint.clone(),
            kind,
            status: database::types::sentinel::SentinelActionStatus::Enqueued,
            reason: None,
            issue,
            payload_json: Some(payload_json),
            created_at: now,
            completed_at: None,
        },
    )
    .await?;
    let outgoing = crate::outbox::Outgoing::new(&SentinelGithubWrite::new(created.id))
        .unwrap_or_else(|error| {
            unreachable!("SentinelGithubWrite is a tiny JSON payload: {error}")
        });
    crate::outbox::send(connection, &outgoing).await?;
    Ok(created)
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
    Ok((now, rows.iter().map(to_tracked).collect()))
}

pub async fn list_findings(
    pool: &database::Pool,
    filter: database::queries::sentinel::ListFindingsFilter,
    limit: std::num::NonZeroU16,
) -> Result<ListFindingsOutcome, database::Error> {
    let page = pool
        .read(async move |connection| {
            database::queries::sentinel::list_findings(connection, &filter, limit).await
        })
        .await?;
    Ok(ListFindingsOutcome::Listed(page))
}

pub async fn get_finding(
    pool: &database::Pool,
    fingerprint: database::types::sentinel::SentinelFingerprint,
) -> Result<GetFindingOutcome<FindingDetail>, database::Error> {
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

pub enum Filing {
    Idle,
    Queued(database::types::SentinelActionId),
    Filed(database::queries::sentinel::IssueRef),
    Failed,
}

pub struct FilingStatus {
    pub finding: database::queries::sentinel::SentinelFinding,
    pub filing: Filing,
}

pub async fn filing_status(
    pool: &database::Pool,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    requested: Option<database::types::SentinelActionId>,
) -> Result<GetFindingOutcome<FilingStatus>, database::Error> {
    pool.read(async move |connection| {
        let Some(finding) =
            database::queries::sentinel::get_finding(connection, &fingerprint).await?
        else {
            return Ok(GetFindingOutcome::NotFound);
        };
        let action =
            database::queries::sentinel::filing_action(connection, &fingerprint, requested).await?;
        let filing = match action {
            None => Filing::Idle,
            Some(action) => match action.status {
                database::types::sentinel::SentinelActionStatus::Enqueued => {
                    if delivery_is_live(connection, action.id).await? {
                        Filing::Queued(action.id)
                    } else {
                        Filing::Failed
                    }
                },
                database::types::sentinel::SentinelActionStatus::Succeeded => {
                    let (Some(repo), Some(number), Some(url)) =
                        (action.issue_repo, action.issue_number, action.issue_url)
                    else {
                        unreachable!("a succeeded sentinel action has an issue")
                    };
                    Filing::Filed(database::queries::sentinel::IssueRef { repo, number, url })
                },
                database::types::sentinel::SentinelActionStatus::Failed => Filing::Failed,
                database::types::sentinel::SentinelActionStatus::Recorded => {
                    unreachable!("filing actions cannot have recorded status")
                },
            },
        };
        Ok(GetFindingOutcome::Found(Box::new(FilingStatus { finding, filing })))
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
        let existing_issue = existing.issue_ref();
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
                issue: existing_issue,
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
        if let Some(pending) = reconcile_pending_action(connection, &fingerprint, now).await? {
            return Ok(FileIssueOutcome::AlreadyQueued {
                finding: Box::new(finding),
                action: pending,
            });
        }
        let reconstructed = match reconstruct_finding(&finding) {
            Ok(reconstructed) => reconstructed,
            Err(error) => return Ok(FileIssueOutcome::CorruptEvidence(error)),
        };
        let (payload, issue_ref) = if finding.state
            == database::types::sentinel::SentinelFindingState::ClosedCompleted
            && let Some(existing_issue) = finding.issue_ref()
            && let Ok(parsed_repo) = sentinel::config::Repo::parse(existing_issue.repo.as_str())
            && let Ok(number_u64) = u64::try_from(*existing_issue.number)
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
                    repo: existing_issue.repo.as_str().to_owned(),
                    number: number_u64,
                    body,
                },
                Some(existing_issue),
            )
        } else {
            let route = config.route_finding(&reconstructed);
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
            )
        };
        let action = enqueue_github_action(
            connection,
            &finding.fingerprint,
            database::types::sentinel::SentinelActionKind::FileIssue,
            issue_ref,
            &payload,
            now,
        )
        .await?;
        Ok(FileIssueOutcome::Queued { finding: Box::new(finding), action })
    })
    .await
}

fn observed_finding(
    finding: &sentinel::finding::Finding,
    seen_at: time::OffsetDateTime,
    state: database::types::sentinel::SentinelFindingState,
    issue: Option<database::queries::sentinel::IssueLink>,
    hold_reason: Option<database::types::NonEmptyText>,
    mute_reason: Option<database::types::NonEmptyText>,
) -> database::queries::sentinel::UpsertObservedFinding {
    database::queries::sentinel::UpsertObservedFinding {
        fingerprint: db_fingerprint(finding.fingerprint()),
        probe: db_probe_name(finding.probe()),
        kind: to_db_kind(finding.kind()),
        subject: db_subject(finding.subject()),
        severity: to_db_severity(finding.severity()),
        title: db_title(finding.title()),
        state,
        issue,
        hold_reason,
        mute_reason,
        runbook: finding.runbook().and_then(non_empty),
        evidence_json: serde_json::to_value(finding.evidence())
            .unwrap_or_else(|error| unreachable!("Evidence always serializes: {error}")),
        seen_at,
    }
}

async fn insert_sighting(
    connection: &mut database::WriteConnection<'_>,
    observed: &database::queries::sentinel::UpsertObservedFinding,
) -> Result<database::types::SentinelSightingId, database::Error> {
    let sighting = database::queries::sentinel::insert_sighting_bounded(
        connection,
        &observed.fingerprint,
        observed.seen_at,
        observed.severity,
        &observed.title,
        &observed.evidence_json,
    )
    .await?;
    Ok(sighting.id)
}

pub struct CommittedPlan {
    pub tally: sentinel::triage::Tally,
    pub actions: Vec<database::queries::sentinel::SentinelAction>,
}

pub async fn commit_plan(
    connection: &mut database::WriteConnection<'_>,
    input: &CommitSweepInput,
) -> Result<CommittedPlan, database::Error> {
    let now = connection.now().get();
    let current = match &input.coverage {
        Coverage::Notification(notification) => Some(notification.current(connection).await?),
        Coverage::Sweep { .. } => None,
    };
    let best_ledger = sentinel::ledger::index_best(&input.ledger);
    let mut sorted_ledger: Vec<_> = best_ledger
        .values()
        .copied()
        .filter(|entry| current.as_ref().is_none_or(|keys| keys.contains_key(&entry.fingerprint())))
        .collect();
    sorted_ledger.sort_by_key(|entry| entry.fingerprint());
    let mut superseded_ledger = std::collections::BTreeSet::new();
    for entry in sorted_ledger {
        let fp = db_fingerprint(entry.fingerprint());
        let Some(existing) =
            database::queries::sentinel::get_finding_for_update(connection, &fp).await?
        else {
            continue;
        };
        if existing.evidence_json["kind"] == "test" {
            let repo = serde_json::from_value::<sentinel::config::Repo>(
                existing.evidence_json["repo"].clone(),
            );
            if !repo.is_ok_and(|repo| repo.same_repository(entry.repo())) {
                tracing::warn!(
                    fingerprint = fp.as_str(),
                    "ignoring Sentinel issue outside the project repository"
                );
                superseded_ledger.insert(entry.fingerprint());
                continue;
            }
        }
        if existing
            .issue_updated_at
            .is_some_and(|at| at > input.ledger_started_at && at > entry.updated_at())
        {
            superseded_ledger.insert(entry.fingerprint());
            continue;
        }
        let Some(issue) = issue_link_from_ledger(entry) else {
            continue;
        };
        let state = match entry.state() {
            sentinel::ledger::IssueState::Open => {
                database::queries::sentinel::GithubIssueState::Open
            },
            sentinel::ledger::IssueState::ClosedCompleted => {
                database::queries::sentinel::GithubIssueState::ClosedCompleted
            },
            sentinel::ledger::IssueState::ClosedNotPlanned => {
                database::queries::sentinel::GithubIssueState::ClosedNotPlanned
            },
        };
        let sync = database::queries::sentinel::SyncGithubIssue { issue, state };
        drop(
            database::queries::sentinel::sync_github_issue(connection, existing, &sync, now)
                .await?,
        );
    }

    let since = now - time::Duration::DAY;
    let listed: Vec<_> = input
        .ledger
        .iter()
        .filter(|entry| entry.created_at() > since && entry.created_at() <= now)
        .map(|entry| db_fingerprint(entry.fingerprint()))
        .collect();
    let mut openings_left =
        input.max_opened_per_day.saturating_sub(u32::try_from(listed.len()).unwrap_or(u32::MAX));
    if let Some(limit) = std::num::NonZeroU16::new(
        u16::try_from(openings_left)
            .unwrap_or_else(|_| unreachable!("configured daily budget fits in u16")),
    ) && input.active_items.iter().any(|item| {
        matches!(
            item.decision,
            PlannedActiveDecision::Open { .. } | PlannedActiveDecision::Reopen { .. }
        )
    }) {
        let reserved = database::queries::sentinel::reserved_openings(
            connection,
            &listed,
            since,
            <SentinelGithubWrite as crate::outbox::Message>::ADDRESS,
            limit,
        )
        .await?;
        openings_left -= reserved;
    }
    let mut seen_fingerprints = Vec::with_capacity(input.active_items.len());
    let mut actions = Vec::with_capacity(input.active_items.len() + input.quiet_items.len());
    for item in &input.active_items {
        let fp = db_fingerprint(item.finding.fingerprint());
        seen_fingerprints.push(fp.clone());
        if superseded_ledger.contains(&item.finding.fingerprint()) {
            continue;
        }
        let existing = database::queries::sentinel::get_finding_for_update(connection, &fp).await?;
        let previous_alert = existing.as_ref().and_then(webhook::stored_alert);
        let mut finding = std::borrow::Cow::Borrowed(&item.finding);
        if let (Some(incoming), Some(previous)) = (finding.alert(), &previous_alert) {
            if previous.supersedes(incoming) {
                continue;
            }
            if !incoming.same_instance(previous)
                && incoming.instances() != sentinel::finding::AlertInstances::Shared
            {
                finding.to_mut().mark_shared_alert();
            }
        }
        let seen_at = match &input.coverage {
            Coverage::Sweep { started_at, .. } => {
                if existing.as_ref().is_some_and(|row| row.last_seen > *started_at) {
                    continue;
                }
                *started_at
            },
            Coverage::Notification(_) => {
                match current.as_ref().and_then(|keys| keys.get(&item.finding.fingerprint())) {
                    Some(webhook::Presence::Active(seen_at)) => *seen_at,
                    _ => continue,
                }
            },
        };
        let ledger_entry = best_ledger
            .get(&item.finding.fingerprint())
            .copied()
            .filter(|entry| finding.accepts_repo(entry.repo()));
        let ledger_issue = ledger_entry.and_then(issue_link_from_ledger);
        let existing_issue =
            existing.as_ref().and_then(database::queries::sentinel::SentinelFinding::issue_link);
        let issue = ledger_issue.clone().or_else(|| existing_issue.clone());
        let needs_opening = match &item.decision {
            PlannedActiveDecision::Open { .. } => issue.is_none(),
            PlannedActiveDecision::Reopen { .. } => true,
            _ => false,
        };
        let pending_opening = if needs_opening {
            reconcile_pending_action(connection, &fp, now).await?
        } else {
            None
        };
        let held_for_day;
        let decision = if needs_opening && openings_left == 0 && pending_opening.is_none() {
            held_for_day = PlannedActiveDecision::Held {
                hold: sentinel::triage::Hold::DayBudget,
                entry: ledger_entry.cloned(),
            };
            &held_for_day
        } else {
            &item.decision
        };
        let existing_mute_reason = existing.as_ref().and_then(|row| row.mute_reason.clone());
        let existing_is_muted = existing
            .as_ref()
            .is_some_and(|row| row.state == database::types::sentinel::SentinelFindingState::Muted);
        let (state, hold_reason, mute_reason) = if existing_is_muted
            && existing_mute_reason.is_some()
        {
            (
                database::types::sentinel::SentinelFindingState::Muted,
                None,
                existing_mute_reason.clone(),
            )
        } else if ledger_issue.is_some() {
            match ledger_entry.map(sentinel::ledger::LedgerEntry::state) {
                Some(sentinel::ledger::IssueState::ClosedNotPlanned) => {
                    (database::types::sentinel::SentinelFindingState::ClosedNotPlanned, None, None)
                },
                Some(sentinel::ledger::IssueState::ClosedCompleted) => (
                    database::types::sentinel::SentinelFindingState::ClosedCompleted,
                    match decision {
                        PlannedActiveDecision::Held { hold, .. } => non_empty(&hold.to_string()),
                        _ => None,
                    },
                    None,
                ),
                Some(sentinel::ledger::IssueState::Open) => {
                    (database::types::sentinel::SentinelFindingState::Open, None, None)
                },
                None => unreachable!("ledger_issue is only Some when ledger_entry is Some"),
            }
        } else if existing_issue.is_some()
            && let Some(ref row) = existing
        {
            let preserved_state = match row.state {
                database::types::sentinel::SentinelFindingState::Quiet
                | database::types::sentinel::SentinelFindingState::Open
                | database::types::sentinel::SentinelFindingState::Held => {
                    database::types::sentinel::SentinelFindingState::Open
                },
                database::types::sentinel::SentinelFindingState::ClosedCompleted => {
                    database::types::sentinel::SentinelFindingState::ClosedCompleted
                },
                database::types::sentinel::SentinelFindingState::ClosedNotPlanned => {
                    database::types::sentinel::SentinelFindingState::ClosedNotPlanned
                },
                database::types::sentinel::SentinelFindingState::Muted => {
                    database::types::sentinel::SentinelFindingState::Muted
                },
            };
            let next_hold = if preserved_state
                == database::types::sentinel::SentinelFindingState::ClosedCompleted
            {
                match decision {
                    PlannedActiveDecision::Held { hold, .. } => non_empty(&hold.to_string()),
                    _ => None,
                }
            } else {
                None
            };
            (preserved_state, next_hold, None)
        } else {
            let hold_text = match decision {
                PlannedActiveDecision::Held { hold, .. } => non_empty(&hold.to_string()),
                _ => None,
            };
            (database::types::sentinel::SentinelFindingState::Held, hold_text, None)
        };
        let observed = observed_finding(
            &finding,
            seen_at,
            state,
            issue.clone(),
            hold_reason,
            mute_reason.clone(),
        );
        drop(database::queries::sentinel::upsert_observed_finding(connection, &observed).await?);
        if matches!(input.coverage, Coverage::Sweep { .. }) {
            insert_sighting(connection, &observed).await?;
        }

        let is_not_planned =
            state == database::types::sentinel::SentinelFindingState::ClosedNotPlanned;
        let action = if state == database::types::sentinel::SentinelFindingState::Muted {
            let reason = mute_reason
                .as_ref()
                .and_then(|text| non_empty(&format!("muted: {}", &**text)))
                .unwrap_or_else(|| {
                    non_empty("muted in ledger")
                        .unwrap_or_else(|| unreachable!("static text is non-empty"))
                });
            record_action(
                connection,
                &fp,
                database::types::sentinel::SentinelActionKind::Hold,
                Some(reason),
                issue.as_ref().map(|link| link.reference.clone()),
                now,
            )
            .await?
        } else {
            match decision {
                PlannedActiveDecision::Open { payload } => {
                    if let Some(ref existing_link) = issue {
                        let (kind, reason) = if is_not_planned {
                            (
                                database::types::sentinel::SentinelActionKind::Hold,
                                non_empty("issue already closed as not planned"),
                            )
                        } else {
                            (database::types::sentinel::SentinelActionKind::Keep, None)
                        };
                        record_action(
                            connection,
                            &fp,
                            kind,
                            reason,
                            Some(existing_link.reference.clone()),
                            now,
                        )
                        .await?
                    } else if let Some(pending) = pending_opening {
                        pending
                    } else {
                        openings_left -= 1;
                        enqueue_github_action(
                            connection,
                            &fp,
                            database::types::sentinel::SentinelActionKind::Open,
                            None,
                            payload,
                            now,
                        )
                        .await?
                    }
                },
                PlannedActiveDecision::Comment { entry, payload } => {
                    if let Some(pending) = reconcile_pending_action(connection, &fp, now).await? {
                        pending
                    } else {
                        enqueue_github_action(
                            connection,
                            &fp,
                            database::types::sentinel::SentinelActionKind::Comment,
                            issue_ref_from_ledger(entry),
                            payload,
                            now,
                        )
                        .await?
                    }
                },
                PlannedActiveDecision::Reopen { entry, payload } => {
                    if let Some(pending) = pending_opening {
                        pending
                    } else {
                        openings_left -= 1;
                        enqueue_github_action(
                            connection,
                            &fp,
                            database::types::sentinel::SentinelActionKind::Reopen,
                            issue_ref_from_ledger(entry),
                            payload,
                            now,
                        )
                        .await?
                    }
                },
                PlannedActiveDecision::Keep { entry } => {
                    database::queries::sentinel::insert_action(
                        connection,
                        &database::queries::sentinel::NewSentinelAction {
                            fingerprint: fp.clone(),
                            kind: database::types::sentinel::SentinelActionKind::Keep,
                            status: database::types::sentinel::SentinelActionStatus::Recorded,
                            reason: None,
                            issue: issue_ref_from_ledger(entry),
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
                    database::queries::sentinel::insert_action(
                        connection,
                        &database::queries::sentinel::NewSentinelAction {
                            fingerprint: fp.clone(),
                            kind: database::types::sentinel::SentinelActionKind::Hold,
                            status: database::types::sentinel::SentinelActionStatus::Recorded,
                            reason: Some(reason),
                            issue: entry.as_ref().and_then(issue_ref_from_ledger),
                            payload_json: None,
                            created_at: now,
                            completed_at: Some(now),
                        },
                    )
                    .await?
                },
            }
        };
        actions.push(action);
    }

    if let Coverage::Sweep { failed_probes, started_at } = &input.coverage {
        let failed_probes: Vec<_> = failed_probes.iter().map(db_probe_name).collect();
        database::queries::sentinel::increment_absent_sweeps(
            connection,
            &seen_fingerprints,
            &failed_probes,
            *started_at,
        )
        .await?;
    }

    for quiet in &input.quiet_items {
        if superseded_ledger.contains(&quiet.fingerprint) {
            continue;
        }
        if current.as_ref().is_some_and(|keys| {
            !matches!(keys.get(&quiet.fingerprint), Some(webhook::Presence::Absent))
        }) {
            continue;
        }
        let fp = db_fingerprint(quiet.fingerprint);
        let Some(existing) =
            database::queries::sentinel::get_finding_for_update(connection, &fp).await?
        else {
            continue;
        };
        if existing.state != database::types::sentinel::SentinelFindingState::Open
            || existing.quiet_notified_at.is_some()
            || existing.last_seen != quiet.last_seen
        {
            continue;
        }
        let action = match &quiet.decision {
            PlannedQuietDecision::Quiet { entry, payload } => {
                if let Some(pending) = reconcile_pending_action(connection, &fp, now).await? {
                    pending
                } else {
                    enqueue_github_action(
                        connection,
                        &fp,
                        database::types::sentinel::SentinelActionKind::Quiet,
                        issue_ref_from_ledger(entry),
                        payload,
                        now,
                    )
                    .await?
                }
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
                        issue: existing.issue_ref(),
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

    let mut tally = sentinel::triage::Tally::default();
    for action in &actions {
        let counter = match action.kind {
            database::types::sentinel::SentinelActionKind::FileIssue
                if action.issue_number.is_some() =>
            {
                &mut tally.reopened
            },
            database::types::sentinel::SentinelActionKind::Open
            | database::types::sentinel::SentinelActionKind::FileIssue => &mut tally.opened,
            database::types::sentinel::SentinelActionKind::Reopen => &mut tally.reopened,
            database::types::sentinel::SentinelActionKind::Comment => &mut tally.commented,
            database::types::sentinel::SentinelActionKind::Quiet => &mut tally.quieted,
            database::types::sentinel::SentinelActionKind::Keep => &mut tally.kept,
            database::types::sentinel::SentinelActionKind::Hold
            | database::types::sentinel::SentinelActionKind::Mute => &mut tally.held,
        };
        *counter += 1;
    }
    Ok(CommittedPlan { tally, actions })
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
        if action.status != database::types::sentinel::SentinelActionStatus::Enqueued {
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

pub async fn mark_action_already_handled(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    issue: database::queries::sentinel::IssueRef,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        let marked =
            database::queries::sentinel::mark_action_succeeded(connection, action_id, &issue, now)
                .await?;
        if marked.is_none() {
            tracing::warn!(
                action_id = *action_id,
                "sentinel action was no longer enqueued when marking already handled"
            );
        }
        Ok(())
    })
    .await
}

pub async fn complete_github_open(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    issue: database::queries::sentinel::IssueRef,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        let finding =
            database::queries::sentinel::apply_github_open(connection, &fingerprint, &issue, now)
                .await?;
        if finding.is_none() {
            tracing::warn!(
                action_id = *action_id,
                fingerprint = fingerprint.as_str(),
                "sentinel finding vanished before recording GitHub open"
            );
        }
        let marked =
            database::queries::sentinel::mark_action_succeeded(connection, action_id, &issue, now)
                .await?;
        if marked.is_none() {
            tracing::warn!(
                action_id = *action_id,
                "sentinel open action was no longer enqueued when completing"
            );
        }
        Ok(())
    })
    .await
}

pub async fn complete_github_comment(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    issue: database::queries::sentinel::IssueRef,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        let finding =
            database::queries::sentinel::apply_github_comment(connection, &fingerprint, now)
                .await?;
        if finding.is_none() {
            tracing::warn!(
                action_id = *action_id,
                fingerprint = fingerprint.as_str(),
                "sentinel finding missing or unlinked when recording GitHub comment"
            );
        }
        let marked =
            database::queries::sentinel::mark_action_succeeded(connection, action_id, &issue, now)
                .await?;
        if marked.is_none() {
            tracing::warn!(
                action_id = *action_id,
                "sentinel comment action was no longer enqueued when completing"
            );
        }
        Ok(())
    })
    .await
}

pub async fn complete_github_reopen(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    issue: database::queries::sentinel::IssueRef,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        let finding =
            database::queries::sentinel::apply_github_reopen(connection, &fingerprint, now).await?;
        if finding.is_none() {
            tracing::warn!(
                action_id = *action_id,
                fingerprint = fingerprint.as_str(),
                "sentinel finding missing or unlinked when recording GitHub reopen"
            );
        }
        let marked =
            database::queries::sentinel::mark_action_succeeded(connection, action_id, &issue, now)
                .await?;
        if marked.is_none() {
            tracing::warn!(
                action_id = *action_id,
                "sentinel reopen action was no longer enqueued when completing"
            );
        }
        Ok(())
    })
    .await
}

pub async fn complete_github_quiet(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    issue: database::queries::sentinel::IssueRef,
    closed: bool,
) -> Result<(), database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        let Some(action) =
            database::queries::sentinel::mark_action_succeeded(connection, action_id, &issue, now)
                .await?
        else {
            return Ok(());
        };
        let Some(row) = database::queries::sentinel::apply_github_quiet(
            connection,
            &action.fingerprint,
            closed,
            now,
        )
        .await?
        else {
            tracing::warn!(
                action_id = *action_id,
                fingerprint = action.fingerprint.as_str(),
                "sentinel finding missing or unlinked when recording GitHub quiet"
            );
            return Ok(());
        };
        if closed
            && *row.absent_sweeps == 0
            && row.kind == database::types::sentinel::SentinelProbeKind::Alert
            && row.state == database::types::sentinel::SentinelFindingState::ClosedCompleted
        {
            webhook::retriage_after_close(connection, &row).await?;
        }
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
        let updated = database::queries::sentinel::record_action_error(
            connection,
            action_id,
            &error_text,
            permanent,
            now,
        )
        .await?;
        if updated.is_none() {
            tracing::warn!(
                action_id = *action_id,
                permanent,
                "sentinel action was no longer enqueued when recording write error"
            );
        }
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
