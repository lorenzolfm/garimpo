pub mod filing;
pub mod flaky;
pub mod investigation;
pub mod learning;
pub mod observability;
pub mod restarts;
pub mod signals;
pub mod suggestions;
pub mod webhook;

const UNMUTED: &str = "someone unmuted it, and the next sweep decides";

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

impl SentinelWritePayload {
    const fn starts_work(&self) -> bool {
        match self {
            Self::Open { .. } | Self::Reopen { .. } => true,
            Self::Comment { .. } | Self::Quiet { .. } => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweepSummary {
    pub findings_observed: u32,
    pub probe_failures: u32,
    pub failed_probes: Vec<crate::checks::FailedProbe>,
    pub tally: sentinel::triage::Tally,
    pub refusals: std::collections::BTreeMap<&'static str, u32>,
    pub slow: bool,
    pub actions: Vec<database::queries::sentinel::SentinelAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Schedule,
    Person,
}

#[derive(Debug)]
pub enum SweepError {
    AlreadyRunning,
    Paused,
    TimedOut,
    Database(database::Error),
    Ledger(String),
}

impl std::fmt::Display for SweepError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning => formatter.write_str("a sentinel sweep is already running"),
            Self::Paused => formatter.write_str("sentinel is paused"),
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
pub struct ListedFindings {
    pub page: database::queries::sentinel::FindingsPage,
    pub waiting: std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        database::queries::sentinel::SentinelAction,
    >,
    pub grades: std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        sentinel::grade::Grade,
    >,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FindingDetail {
    pub finding: database::queries::sentinel::SentinelFinding,
    pub suggestion: Option<suggestions::Suggestion>,
    pub investigation: Option<investigation::Investigation>,
    pub sightings: Vec<database::queries::sentinel::SentinelSighting>,
    pub actions: Vec<database::queries::sentinel::SentinelAction>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListFindingsOutcome {
    Listed(ListedFindings),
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
    SuggestionChanged(Box<database::queries::sentinel::SentinelFinding>),
    StartedElsewhere(Box<database::queries::sentinel::SentinelFinding>),
    Paused,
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnmuteOutcome {
    Unmuted,
    NotMuted,
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadWriteJobOutcome {
    Ready {
        action: Box<database::queries::sentinel::SentinelAction>,
        finding: Box<database::queries::sentinel::SentinelFinding>,
        payload: Box<suggestions::SentinelWrite>,
        paused: bool,
    },
    AlreadyCompleted,
    NotFound,
    InvalidPayload(String),
}

#[derive(Debug, Clone)]
pub enum PlannedActiveDecision {
    Open { write: suggestions::SentinelWrite },
    Comment { entry: sentinel::ledger::LedgerEntry, write: suggestions::SentinelWrite },
    Reopen { entry: sentinel::ledger::LedgerEntry, write: suggestions::SentinelWrite },
    Keep { entry: sentinel::ledger::LedgerEntry },
    Held { hold: sentinel::triage::Hold, entry: Option<sentinel::ledger::LedgerEntry> },
}

impl PlannedActiveDecision {
    const fn is_for_a_muted_finding(&self) -> bool {
        matches!(self, Self::Held { hold: sentinel::triage::Hold::MutedInLedger { .. }, .. })
    }
}

#[derive(Debug, Clone)]
pub struct PlannedActiveItem {
    pub finding: sentinel::finding::Finding,
    pub grade: sentinel::grade::Grade,
    pub decision: PlannedActiveDecision,
    pub explanation: Option<Box<sentinel::explain::Explanation>>,
}

#[derive(Debug, Clone)]
pub enum PlannedQuietDecision {
    Quiet { entry: Box<sentinel::ledger::LedgerEntry>, write: Box<suggestions::SentinelWrite> },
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
    pub limits: sentinel::budget::Limits,
    pub withdraw_after: time::Duration,
    pub quiet_after: time::Duration,
    pub ledger: Vec<sentinel::ledger::LedgerEntry>,
    pub active_items: Vec<PlannedActiveItem>,
    pub quiet_items: Vec<PlannedQuietItem>,
    pub over: Vec<sentinel::finding::Finding>,
    pub coverage: Coverage,
    pub study: Option<learning::Study>,
}

#[derive(Debug, Clone)]
pub enum Coverage {
    Sweep {
        started_at: time::OffsetDateTime,
        slow: bool,
        unswept_probes: Vec<sentinel::config::ProbeName>,
    },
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
        sentinel::finding::ProbeKind::Flaky => database::types::sentinel::SentinelProbeKind::Flaky,
        sentinel::finding::ProbeKind::Digest => {
            database::types::sentinel::SentinelProbeKind::Digest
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
        database::types::sentinel::SentinelProbeKind::Flaky => sentinel::finding::ProbeKind::Flaky,
        database::types::sentinel::SentinelProbeKind::Digest => {
            sentinel::finding::ProbeKind::Digest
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

pub(crate) fn non_empty(text: &str) -> Option<database::types::NonEmptyText> {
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
    waiting: Option<sentinel::triage::SuggestionKind>,
    past: sentinel::grade::Past,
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
        snoozed_until: row.snoozed_until,
        waiting,
        past,
    }
}

const fn suggestion_kind(
    kind: database::types::sentinel::SentinelActionKind,
) -> Option<sentinel::triage::SuggestionKind> {
    match kind {
        database::types::sentinel::SentinelActionKind::Open => {
            Some(sentinel::triage::SuggestionKind::Open)
        },
        database::types::sentinel::SentinelActionKind::Comment => {
            Some(sentinel::triage::SuggestionKind::Comment)
        },
        database::types::sentinel::SentinelActionKind::Reopen => {
            Some(sentinel::triage::SuggestionKind::Reopen)
        },
        database::types::sentinel::SentinelActionKind::Quiet => {
            Some(sentinel::triage::SuggestionKind::Quiet)
        },
        database::types::sentinel::SentinelActionKind::Keep
        | database::types::sentinel::SentinelActionKind::Hold
        | database::types::sentinel::SentinelActionKind::FileIssue
        | database::types::sentinel::SentinelActionKind::Mute
        | database::types::sentinel::SentinelActionKind::Unmute
        | database::types::sentinel::SentinelActionKind::Snooze => None,
    }
}

pub(crate) fn reconstruct_finding(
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
pub fn title_of(row: &database::queries::sentinel::SentinelFinding) -> String {
    reconstruct_finding(row)
        .map_or_else(|_| row.title.as_str().to_owned(), |finding| finding.title().to_owned())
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

pub(crate) async fn is_filing(
    connection: &mut database::ReadConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
) -> Result<bool, database::Error> {
    match database::queries::sentinel::find_pending_action(connection, fingerprint).await? {
        Some(pending) => delivery_is_live(connection, pending.id).await,
        None => Ok(false),
    }
}

async fn reconcile_pending(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    pending: Option<database::queries::sentinel::SentinelAction>,
    now: time::OffsetDateTime,
) -> Result<Option<database::queries::sentinel::SentinelAction>, database::Error> {
    let Some(pending) = pending else {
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

async fn reconcile_pending_action(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    now: time::OffsetDateTime,
) -> Result<Option<database::queries::sentinel::SentinelAction>, database::Error> {
    let pending = database::queries::sentinel::find_pending_action(connection, fingerprint).await?;
    reconcile_pending(connection, fingerprint, pending, now).await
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
            grade: None,
            explained: false,
            created_at: now,
            completed_at: Some(now),
        },
    )
    .await
}

async fn send_github_write(
    connection: &mut database::WriteConnection<'_>,
    action_id: database::types::SentinelActionId,
) -> Result<(), database::Error> {
    let outgoing = crate::outbox::Outgoing::new(&SentinelGithubWrite::new(action_id))
        .unwrap_or_else(|error| {
            unreachable!("SentinelGithubWrite is a tiny JSON payload: {error}")
        });
    crate::outbox::send(connection, &outgoing).await?;
    Ok(())
}

async fn enqueue_github_action(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    issue: Option<database::queries::sentinel::IssueRef>,
    write: &suggestions::SentinelWrite,
    now: time::OffsetDateTime,
) -> Result<database::queries::sentinel::SentinelAction, database::Error> {
    let created = database::queries::sentinel::insert_action(
        connection,
        &database::queries::sentinel::NewSentinelAction {
            fingerprint: fingerprint.clone(),
            kind: database::types::sentinel::SentinelActionKind::FileIssue,
            status: database::types::sentinel::SentinelActionStatus::Enqueued,
            reason: None,
            issue,
            payload_json: Some(write.to_json()),
            grade: None,
            explained: false,
            created_at: now,
            completed_at: None,
        },
    )
    .await?;
    send_github_write(connection, created.id).await?;
    Ok(created)
}

pub struct SweepHistory {
    pub now: time::OffsetDateTime,
    pub control: database::queries::sentinel::SentinelControl,
    pub tracked: Vec<sentinel::triage::TrackedFinding>,
    pub suggested: Vec<sentinel::budget::Suggested>,
    pub explained_at: Vec<time::OffsetDateTime>,
    pub changes: Vec<sentinel::learn::Change>,
}

pub async fn load_history(pool: &database::Pool) -> Result<SweepHistory, database::Error> {
    pool.read(async move |connection| {
        let now = connection.now().get();
        let control = database::queries::sentinel::control(connection).await?;
        let rows = database::queries::sentinel::list_tracked_findings(connection).await?;
        let waiting: std::collections::BTreeMap<_, _> =
            database::queries::sentinel::list_waiting_kinds(connection)
                .await?
                .into_iter()
                .filter_map(|row| Some((row.fingerprint, suggestion_kind(row.kind)?)))
                .collect();
        let (suggested, explained_at) =
            suggestions::suggested_since_yesterday(connection, now).await?;
        let fingerprints: Vec<_> = rows.iter().map(|row| row.fingerprint.clone()).collect();
        let pasts = crate::inbox::past::Pasts::load(connection, &fingerprints).await?;
        let tracked = rows
            .iter()
            .map(|row| {
                let waiting = waiting.get(&row.fingerprint).copied();
                to_tracked(row, waiting, pasts.of(&row.fingerprint))
            })
            .collect();
        let changes = learning::accepted(connection).await?;
        Ok(SweepHistory { now, control, tracked, suggested, explained_at, changes })
    })
    .await
}

pub async fn list_findings(
    pool: &database::Pool,
    filter: database::queries::sentinel::ListFindingsFilter,
    limit: std::num::NonZeroU16,
) -> Result<ListFindingsOutcome, database::Error> {
    let listed = pool
        .read(async move |connection| {
            let page =
                database::queries::sentinel::list_findings(connection, &filter, limit).await?;
            let shown: Vec<_> = page.findings.iter().map(|row| row.fingerprint.clone()).collect();
            let waiting =
                database::queries::sentinel::waiting_suggestions_for(connection, &shown).await?;
            let waiting = waiting.into_iter().map(|row| (row.fingerprint.clone(), row)).collect();
            let grades = crate::inbox::grades(connection, page.findings.clone()).await?;
            Ok(ListedFindings { page, waiting, grades })
        })
        .await?;
    Ok(ListFindingsOutcome::Listed(listed))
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
        let suggestion = suggestions::waiting_for(connection, &fingerprint)
            .await?
            .and_then(suggestions::Suggestion::from_action);
        let investigation = investigation::load(connection, &fingerprint).await?;
        Ok(GetFindingOutcome::Found(Box::new(FindingDetail {
            finding,
            suggestion,
            investigation,
            sightings,
            actions,
        })))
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
    pub suggestion: Option<suggestions::Suggestion>,
    pub investigation: Option<investigation::Investigation>,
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
                database::types::sentinel::SentinelActionStatus::Recorded
                | database::types::sentinel::SentinelActionStatus::Suggested
                | database::types::sentinel::SentinelActionStatus::Withdrawn => {
                    unreachable!("filing_action gives only actions that a person started")
                },
            },
        };
        let suggestion = suggestions::waiting_for(connection, &fingerprint)
            .await?
            .and_then(suggestions::Suggestion::from_action);
        let investigation = investigation::load(connection, &fingerprint).await?;
        let status = FilingStatus { finding, filing, suggestion, investigation };
        Ok(GetFindingOutcome::Found(Box::new(status)))
    })
    .await
}

pub(crate) async fn mute(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    reason: &database::types::NonEmptyText,
) -> Result<MuteOutcome, database::Error> {
    let now = connection.now().get();
    let Some(existing) =
        database::queries::sentinel::get_finding_for_update(connection, fingerprint).await?
    else {
        return Ok(MuteOutcome::NotFound);
    };
    let existing_issue = existing.issue_ref();
    let Some(finding) =
        database::queries::sentinel::mute_finding(connection, fingerprint, reason, now).await?
    else {
        return Ok(MuteOutcome::NotFound);
    };
    if let Some(waiting) = suggestions::waiting_for(connection, fingerprint).await? {
        suggestions::withdraw(connection, waiting.id, "the finding was muted").await?;
    }
    let action = record_action(
        connection,
        &finding.fingerprint,
        database::types::sentinel::SentinelActionKind::Mute,
        Some(reason.clone()),
        existing_issue,
        now,
    )
    .await?;
    Ok(MuteOutcome::Muted { finding: Box::new(finding), action: Box::new(action) })
}

pub async fn mute_finding(
    pool: &database::Pool,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    reason: database::types::NonEmptyText,
) -> Result<MuteOutcome, database::Error> {
    pool.write(async move |connection| mute(connection, &fingerprint, &reason).await).await
}

pub(crate) async fn unmute(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
) -> Result<UnmuteOutcome, database::Error> {
    let now = connection.now().get();
    let Some(muted) =
        database::queries::sentinel::get_finding_for_update(connection, fingerprint).await?
    else {
        return Ok(UnmuteOutcome::NotFound);
    };
    let until_decided = non_empty(UNMUTED).unwrap_or_else(|| unreachable!("the reason has text"));
    let Some(finding) =
        database::queries::sentinel::unmute_finding(connection, &muted, &until_decided).await?
    else {
        return Ok(UnmuteOutcome::NotMuted);
    };
    drop(
        record_action(
            connection,
            fingerprint,
            database::types::sentinel::SentinelActionKind::Unmute,
            Some(until_decided),
            finding.issue_ref(),
            now,
        )
        .await?,
    );
    Ok(UnmuteOutcome::Unmuted)
}

pub async fn file_issue(
    pool: &database::Pool,
    config: std::sync::Arc<sentinel::config::Config>,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    request: suggestions::FilingRequest,
    by: crate::inbox::deeds::By,
) -> Result<FileIssueOutcome, database::Error> {
    pool.write(async move |connection| {
        let now = connection.now().get();
        if database::queries::sentinel::control(connection).await?.paused() {
            return Ok(FileIssueOutcome::Paused);
        }
        let Some(finding) =
            database::queries::sentinel::get_finding_for_update(connection, &fingerprint).await?
        else {
            return Ok(FileIssueOutcome::NotFound);
        };
        if matches!(
            finding.state,
            database::types::sentinel::SentinelFindingState::Muted
                | database::types::sentinel::SentinelFindingState::ClosedNotPlanned
        ) {
            return Ok(FileIssueOutcome::Muted(Box::new(finding)));
        }
        if let Some(pending) = reconcile_pending_action(connection, &fingerprint, now).await? {
            return Ok(FileIssueOutcome::AlreadyQueued {
                finding: Box::new(finding),
                action: pending,
            });
        }
        let waiting = suggestions::waiting_for(connection, &fingerprint).await?;
        let shown = waiting.clone().and_then(suggestions::Suggestion::from_action);
        if !request.accepts(shown.as_ref()) {
            return Ok(FileIssueOutcome::SuggestionChanged(Box::new(finding)));
        }
        if let Some(waiting) = waiting {
            let quiet_after = config.policy().quiet_after();
            if let Some(reason) = suggestions::misfit(waiting.kind, &finding, now, quiet_after) {
                suggestions::withdraw(connection, waiting.id, reason).await?;
                return Ok(FileIssueOutcome::SuggestionChanged(Box::new(finding)));
            }
        }
        let reconstructed = reconstruct_finding(&finding);
        let planned = match (filing::waiting(connection, &fingerprint).await?, &reconstructed) {
            (Some(planned), _) => planned,
            (None, Ok(readable)) => {
                let visibilities = suggestions::Visibilities::load(connection).await?;
                filing::plan(connection, &config, &finding, readable, &visibilities).await?
            },
            (None, Err(error)) => return Ok(FileIssueOutcome::CorruptEvidence(error.clone())),
        };
        let filing = match planned {
            filing::Planned::Ready(filing) => *filing,
            filing::Planned::AlreadyOpen => {
                return Ok(FileIssueOutcome::AlreadyOpen(Box::new(finding)));
            },
            filing::Planned::Unreadable => {
                let error = "the waiting suggestion can't be read".to_owned();
                return Ok(FileIssueOutcome::CorruptEvidence(error));
            },
        };
        if filing.write.write.starts_work() {
            let id = crate::inbox::item::ItemId::Finding(finding.fingerprint.clone());
            if crate::inbox::problem::is_started_elsewhere(connection, &id).await? {
                return Ok(FileIssueOutcome::StartedElsewhere(Box::new(finding)));
            }
        }
        let (write, solution) = match &request {
            suggestions::FilingRequest::Written(written) => {
                let readable = match &reconstructed {
                    Ok(readable) => readable,
                    Err(error) => return Ok(FileIssueOutcome::CorruptEvidence(error.clone())),
                };
                let ending = filing.ending(readable, &config);
                let write = filing
                    .written(&written.draft, &ending)
                    .filter(|_| filing.digest() == written.digest);
                let Some(write) = write else {
                    return Ok(FileIssueOutcome::SuggestionChanged(Box::new(finding)));
                };
                (write, written.solution.as_ref())
            },
            suggestions::FilingRequest::WhateverWaits | suggestions::FilingRequest::Shown(_) => {
                (filing.write, None)
            },
        };
        let action = if let Some(waiting) = filing.waiting {
            let action = database::queries::sentinel::queue_suggestion(
                connection,
                waiting,
                &write.to_json(),
            )
            .await?
            .unwrap_or_else(|| unreachable!("the finding's lock holds its suggestion"));
            send_github_write(connection, action.id).await?;
            action
        } else {
            enqueue_github_action(connection, &finding.fingerprint, filing.issue, &write, now)
                .await?
        };
        let item = database::queries::inbox::Item::Finding(finding.fingerprint.clone());
        let deed = database::queries::inbox::Deed::Start;
        crate::inbox::deeds::record(connection, &item, &deed, solution, by).await?;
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
    let sighting = database::queries::sentinel::NewSentinelSighting {
        fingerprint: observed.fingerprint.clone(),
        seen_at: observed.seen_at,
        severity: observed.severity,
        title: observed.title.clone(),
        evidence_json: observed.evidence_json.clone(),
    };
    let mut ids = database::queries::sentinel::insert_sightings_bounded(
        connection,
        std::slice::from_ref(&sighting),
    )
    .await?;
    assert_eq!(ids.len(), 1);
    Ok(ids.pop().unwrap_or_else(|| unreachable!("one sighting inserted returns one id")))
}

fn index_by_fingerprint<T>(
    rows: Vec<T>,
    key: impl Fn(&T) -> database::types::sentinel::SentinelFingerprint,
) -> std::collections::BTreeMap<database::types::sentinel::SentinelFingerprint, T> {
    let count = rows.len();
    let mut indexed = std::collections::BTreeMap::new();
    for row in rows {
        let previous = indexed.insert(key(&row), row);
        assert!(previous.is_none(), "each finding fingerprint appears at most once");
    }
    assert_eq!(indexed.len(), count);
    indexed
}

pub struct CommittedPlan {
    pub tally: sentinel::triage::Tally,
    pub refusals: std::collections::BTreeMap<&'static str, u32>,
    pub actions: Vec<database::queries::sentinel::SentinelAction>,
}

#[must_use]
pub enum CommitPlanOutcome {
    Committed(CommittedPlan),
    Paused,
}

enum ActionSlot {
    Ready(Box<database::queries::sentinel::SentinelAction>),
    PendingInsert(database::types::sentinel::SentinelFingerprint),
    PendingRefresh(database::types::SentinelActionId),
}

struct PendingRefresh {
    id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    write: suggestions::SentinelWrite,
    issue: Option<database::queries::sentinel::IssueRef>,
}

enum PendingAction {
    Recorded(database::queries::sentinel::NewSentinelAction),
    Suggested {
        fingerprint: database::types::sentinel::SentinelFingerprint,
        kind: database::types::sentinel::SentinelActionKind,
        issue: Option<database::queries::sentinel::IssueRef>,
        grade: Option<database::types::inbox::InboxGrade>,
        explained: bool,
        created_at: time::OffsetDateTime,
        write: suggestions::SentinelWrite,
    },
}

struct CommitState {
    waiting: std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        database::queries::sentinel::SentinelAction,
    >,
    pending: std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        database::queries::sentinel::SentinelAction,
    >,
    latest: std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        database::queries::sentinel::SentinelAction,
    >,
    action_slots: Vec<ActionSlot>,
    pending_withdrawals: Vec<database::types::SentinelActionId>,
    pending_explanations: Vec<database::queries::sentinel::ReplaceExplanation>,
    pending_refreshes: Vec<PendingRefresh>,
    pending_actions: Vec<PendingAction>,
}

pub async fn commit_plan(
    connection: &mut database::WriteConnection<'_>,
    input: &CommitSweepInput,
) -> Result<CommitPlanOutcome, database::Error> {
    let now = connection.now().get();
    let control = database::queries::sentinel::lock_control(connection).await?;
    if control.paused() {
        return Ok(CommitPlanOutcome::Paused);
    }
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

    let mut all_fingerprints = std::collections::BTreeSet::new();
    for entry in &sorted_ledger {
        all_fingerprints.insert(db_fingerprint(entry.fingerprint()));
    }
    let mut item_fingerprints = std::collections::BTreeSet::new();
    for item in &input.active_items {
        let fp = db_fingerprint(item.finding.fingerprint());
        assert!(
            item_fingerprints.insert(fp.clone()),
            "commit_plan received duplicate active finding fingerprint"
        );
        all_fingerprints.insert(fp);
    }
    for quiet in &input.quiet_items {
        let fp = db_fingerprint(quiet.fingerprint);
        assert!(
            item_fingerprints.insert(fp.clone()),
            "commit_plan received duplicate or overlapping quiet finding fingerprint"
        );
        all_fingerprints.insert(fp);
    }
    assert_eq!(item_fingerprints.len(), input.active_items.len() + input.quiet_items.len());
    let all_fingerprints: Vec<_> = all_fingerprints.into_iter().collect();
    let item_fingerprints: Vec<_> = item_fingerprints.into_iter().collect();
    let mut findings = index_by_fingerprint(
        database::queries::sentinel::get_findings_for_update(connection, &all_fingerprints).await?,
        |row| row.fingerprint.clone(),
    );

    let mut superseded_ledger = std::collections::BTreeSet::new();
    let mut pending_ledger_syncs = Vec::with_capacity(sorted_ledger.len());
    for entry in sorted_ledger {
        let fp = db_fingerprint(entry.fingerprint());
        let Some(existing) = findings.get(&fp).cloned() else {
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
        pending_ledger_syncs.push(database::queries::sentinel::GithubIssueSync { existing, sync });
    }
    if !pending_ledger_syncs.is_empty() {
        let synced =
            database::queries::sentinel::sync_github_issues(connection, &pending_ledger_syncs, now)
                .await?;
        for row in synced {
            findings.insert(row.fingerprint.clone(), row);
        }
    }

    let (suggested, _) = suggestions::suggested_since_yesterday(connection, now).await?;
    let mut budget = sentinel::budget::Budget::new(input.limits, &suggested, now);
    let mut tally = sentinel::triage::Tally::default();
    let mut refusals = std::collections::BTreeMap::new();
    let mut seen_fingerprints = Vec::with_capacity(input.active_items.len());
    let mut pending_findings = Vec::with_capacity(input.active_items.len());
    let mut pending_sightings = if matches!(input.coverage, Coverage::Sweep { .. }) {
        Vec::with_capacity(input.active_items.len())
    } else {
        Vec::new()
    };
    let waiting = suggestions::waiting_for_many(connection, &item_fingerprints).await?;
    let pending = index_by_fingerprint(
        database::queries::sentinel::find_pending_actions(connection, &item_fingerprints).await?,
        |row| row.fingerprint.clone(),
    );
    let latest = index_by_fingerprint(
        database::queries::sentinel::latest_actions_for(connection, &item_fingerprints).await?,
        |row| row.fingerprint.clone(),
    );
    let mut state = CommitState {
        waiting,
        pending,
        latest,
        action_slots: Vec::with_capacity(input.active_items.len() + input.quiet_items.len()),
        pending_withdrawals: Vec::new(),
        pending_explanations: Vec::new(),
        pending_refreshes: Vec::new(),
        pending_actions: Vec::new(),
    };

    for item in &input.active_items {
        let fp = db_fingerprint(item.finding.fingerprint());
        seen_fingerprints.push(fp.clone());
        if superseded_ledger.contains(&item.finding.fingerprint()) {
            continue;
        }
        let existing = findings.get(&fp).cloned();
        let existing_is_muted = existing
            .as_ref()
            .is_some_and(|row| row.state == database::types::sentinel::SentinelFindingState::Muted);
        if item.decision.is_for_a_muted_finding() && !existing_is_muted {
            continue;
        }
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
        let snoozed_until =
            existing.as_ref().and_then(|row| row.snoozed_until).filter(|until| *until > now);
        let planned = match &item.decision {
            PlannedActiveDecision::Open { write } if issue.is_none() => Some(Planned {
                kind: database::types::sentinel::SentinelActionKind::Open,
                issue: None,
                write,
                explanation: item.explanation.as_deref(),
                grade: Some(item.grade),
            }),
            PlannedActiveDecision::Comment { entry, write } => Some(Planned {
                kind: database::types::sentinel::SentinelActionKind::Comment,
                issue: issue_ref_from_ledger(entry),
                write,
                explanation: item.explanation.as_deref(),
                grade: Some(item.grade),
            }),
            PlannedActiveDecision::Reopen { entry, write } => Some(Planned {
                kind: database::types::sentinel::SentinelActionKind::Reopen,
                issue: issue_ref_from_ledger(entry),
                write,
                explanation: item.explanation.as_deref(),
                grade: Some(item.grade),
            }),
            PlannedActiveDecision::Open { .. }
            | PlannedActiveDecision::Keep { .. }
            | PlannedActiveDecision::Held { .. } => None,
        };
        let step = match (planned, &item.decision) {
            (Some(planned), _) => {
                resolve(connection, &fp, planned, &mut state, snoozed_until, &mut budget, now)
                    .await?
            },
            (None, PlannedActiveDecision::Held { hold, .. }) => Step::Hold(hold.clone()),
            (None, _) => Step::Keep,
        };
        let existing_mute_reason = existing.as_ref().and_then(|row| row.mute_reason.clone());
        let (finding_state, hold_reason, mute_reason) = if existing_is_muted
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
                    step.hold_reason(),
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
                step.hold_reason()
            } else {
                None
            };
            (preserved_state, next_hold, None)
        } else {
            (database::types::sentinel::SentinelFindingState::Held, step.hold_reason(), None)
        };
        let observed = observed_finding(
            &finding,
            seen_at,
            finding_state,
            issue.clone(),
            hold_reason,
            mute_reason.clone(),
        );
        if matches!(input.coverage, Coverage::Sweep { .. }) {
            pending_sightings.push(database::queries::sentinel::NewSentinelSighting {
                fingerprint: observed.fingerprint.clone(),
                seen_at: observed.seen_at,
                severity: observed.severity,
                title: observed.title.clone(),
                evidence_json: observed.evidence_json.clone(),
            });
        }
        pending_findings.push(observed);

        let step = match finding_state {
            database::types::sentinel::SentinelFindingState::Muted => {
                Step::Hold(sentinel::triage::Hold::MutedInLedger {
                    reason: mute_reason.map_or_else(String::new, |text| (*text).to_owned()),
                })
            },
            database::types::sentinel::SentinelFindingState::ClosedNotPlanned
                if !matches!(step, Step::Hold(_)) =>
            {
                Step::ClosedNotPlanned
            },
            _ => step,
        };
        let issue = issue.map(|link| link.reference);
        count(&mut tally, &mut refusals, &step);
        carry_out(&fp, step, &mut state, issue, now);
    }

    if !pending_findings.is_empty() {
        let upserted =
            database::queries::sentinel::upsert_observed_findings(connection, &pending_findings)
                .await?;
        assert_eq!(upserted.len(), pending_findings.len());
    }

    if !pending_sightings.is_empty() {
        let inserted =
            database::queries::sentinel::insert_sightings_bounded(connection, &pending_sightings)
                .await?;
        assert_eq!(inserted.len(), pending_sightings.len());
    }

    if let Coverage::Sweep { unswept_probes, started_at, .. } = &input.coverage {
        let unswept_probes: Vec<_> = unswept_probes.iter().map(db_probe_name).collect();
        database::queries::sentinel::increment_absent_sweeps(
            connection,
            &seen_fingerprints,
            &unswept_probes,
            *started_at,
            database::queries::sentinel::StopsAt {
                sweeps_missed: sentinel::grade::SWEEPS_MISSED_TO_STOP,
                last_seen: now - input.withdraw_after,
            },
        )
        .await?;
        restarts::end(connection, &input.over, *started_at).await?;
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
        let Some(existing) = findings.get(&fp) else {
            continue;
        };
        if existing.state != database::types::sentinel::SentinelFindingState::Open
            || existing.quiet_notified_at.is_some()
            || existing.last_seen != quiet.last_seen
        {
            continue;
        }
        let snoozed_until = existing.snoozed_until.filter(|until| *until > now);
        let step = match &quiet.decision {
            PlannedQuietDecision::Quiet { entry, write } => {
                let planned = Planned {
                    kind: database::types::sentinel::SentinelActionKind::Quiet,
                    issue: issue_ref_from_ledger(entry),
                    write,
                    explanation: None,
                    grade: None,
                };
                resolve(connection, &fp, planned, &mut state, snoozed_until, &mut budget, now)
                    .await?
            },
            PlannedQuietDecision::Held { hold } => Step::Hold(hold.clone()),
        };
        count(&mut tally, &mut refusals, &step);
        let issue = existing.issue_ref();
        carry_out(&fp, step, &mut state, issue, now);
    }

    let mut enrich_fingerprints = std::collections::BTreeSet::new();
    for item in &state.pending_refreshes {
        if investigation::needs_enrichment(&item.write) {
            enrich_fingerprints.insert(item.fingerprint.clone());
        }
    }
    for item in &state.pending_actions {
        if let PendingAction::Suggested { fingerprint, write, .. } = item
            && investigation::needs_enrichment(write)
        {
            enrich_fingerprints.insert(fingerprint.clone());
        }
    }
    let enrich_fingerprints: Vec<_> = enrich_fingerprints.into_iter().collect();
    let investigations = investigation::load_many(connection, &enrich_fingerprints).await?;

    if !state.pending_withdrawals.is_empty() {
        let reason = non_empty("Sentinel no longer suggests it")
            .unwrap_or_else(|| unreachable!("each caller gives a reason"));
        let withdrawn = database::queries::sentinel::withdraw_suggestions(
            connection,
            &state.pending_withdrawals,
            &reason,
        )
        .await?;
        assert_eq!(
            withdrawn.len(),
            state.pending_withdrawals.len(),
            "a waiting suggestion is withdrawn once"
        );
    }

    if !state.pending_explanations.is_empty() {
        database::queries::sentinel::replace_explanations(connection, &state.pending_explanations)
            .await?;
    }

    let mut refreshed_by_id = std::collections::BTreeMap::new();
    if !state.pending_refreshes.is_empty() {
        let updates: Vec<_> = state
            .pending_refreshes
            .into_iter()
            .map(|item| {
                let enriched =
                    investigation::enrich_with(&item.write, investigations.get(&item.fingerprint));
                database::queries::sentinel::RefreshSuggestion {
                    id: item.id,
                    payload_json: enriched.to_json(),
                    issue: item.issue,
                }
            })
            .collect();
        let refreshed =
            database::queries::sentinel::refresh_suggestions(connection, &updates).await?;
        assert_eq!(refreshed.len(), updates.len(), "the finding's lock holds its suggestion");
        for action in refreshed {
            let previous = refreshed_by_id.insert(action.id, action);
            assert!(previous.is_none(), "each refreshed suggestion id appears once");
        }
    }

    let pending_inserts: Vec<_> = state
        .pending_actions
        .into_iter()
        .map(|pending| match pending {
            PendingAction::Recorded(action) => action,
            PendingAction::Suggested {
                fingerprint,
                kind,
                issue,
                grade,
                explained,
                created_at,
                write,
            } => {
                let enriched = investigation::enrich_with(&write, investigations.get(&fingerprint));
                database::queries::sentinel::NewSentinelAction {
                    fingerprint,
                    kind,
                    status: database::types::sentinel::SentinelActionStatus::Suggested,
                    reason: None,
                    issue,
                    payload_json: Some(enriched.to_json()),
                    grade,
                    explained,
                    created_at,
                    completed_at: None,
                }
            },
        })
        .collect();
    let inserted_actions = if pending_inserts.is_empty() {
        Vec::new()
    } else {
        database::queries::sentinel::insert_actions(connection, &pending_inserts).await?
    };
    assert_eq!(inserted_actions.len(), pending_inserts.len());
    let mut inserted_actions = inserted_actions.into_iter();
    let actions: Vec<_> = state
        .action_slots
        .into_iter()
        .map(|slot| match slot {
            ActionSlot::Ready(action) => *action,
            ActionSlot::PendingInsert(expected_fingerprint) => {
                let action = inserted_actions
                    .next()
                    .unwrap_or_else(|| unreachable!("one inserted action per pending slot"));
                assert_eq!(action.fingerprint, expected_fingerprint);
                action
            },
            ActionSlot::PendingRefresh(id) => refreshed_by_id
                .remove(&id)
                .unwrap_or_else(|| unreachable!("one refreshed action per refresh slot")),
        })
        .collect();
    assert!(inserted_actions.next().is_none());
    assert!(refreshed_by_id.is_empty());
    assert!(actions.len() <= input.active_items.len() + input.quiet_items.len());

    if let Coverage::Sweep { started_at, slow, .. } = &input.coverage {
        suggestions::withdraw_misfits(connection, now, input.quiet_after).await?;
        let swept_at = control.swept_at.map_or(*started_at, |at| at.max(*started_at));
        let slow_swept_at = if *slow { Some(*started_at) } else { control.slow_swept_at };
        database::queries::sentinel::record_sweep(connection, swept_at, slow_swept_at).await?;
    }
    if let Some(study) = &input.study {
        learning::save(connection, study).await?;
    }
    Ok(CommitPlanOutcome::Committed(CommittedPlan { tally, refusals, actions }))
}

struct Planned<'p> {
    kind: database::types::sentinel::SentinelActionKind,
    issue: Option<database::queries::sentinel::IssueRef>,
    write: &'p suggestions::SentinelWrite,
    explanation: Option<&'p sentinel::explain::Explanation>,
    grade: Option<sentinel::grade::Grade>,
}

enum Step<'p> {
    Suggest(Planned<'p>),
    Waits(Planned<'p>),
    Started(Box<database::queries::sentinel::SentinelAction>),
    Keep,
    ClosedNotPlanned,
    Hold(sentinel::triage::Hold),
}

impl Step<'_> {
    fn hold_reason(&self) -> Option<database::types::NonEmptyText> {
        match self {
            Self::Hold(hold) => non_empty(&hold.to_string()),
            Self::Suggest(_)
            | Self::Waits(_)
            | Self::Started(_)
            | Self::Keep
            | Self::ClosedNotPlanned => None,
        }
    }
}

async fn resolve<'p>(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    planned: Planned<'p>,
    state: &mut CommitState,
    snoozed_until: Option<time::OffsetDateTime>,
    budget: &mut sentinel::budget::Budget,
    now: time::OffsetDateTime,
) -> Result<Step<'p>, database::Error> {
    let pending = state.pending.remove(fingerprint);
    if let Some(started) = reconcile_pending(connection, fingerprint, pending, now).await? {
        return Ok(Step::Started(Box::new(started)));
    }
    if let Some(until) = snoozed_until {
        return Ok(Step::Hold(sentinel::triage::Hold::Snoozed { until }));
    }
    if state.waiting.get(fingerprint).is_some_and(|row| row.kind == planned.kind) {
        return Ok(Step::Waits(planned));
    }
    let urgency = suggestions::urgency(planned.kind, planned.grade);
    Ok(match budget.try_spend(&planned.write.repo(), urgency) {
        Ok(()) => Step::Suggest(planned),
        Err(hold) => Step::Hold(hold),
    })
}

fn count(
    tally: &mut sentinel::triage::Tally,
    refusals: &mut std::collections::BTreeMap<&'static str, u32>,
    step: &Step<'_>,
) {
    let counter = match step {
        Step::Suggest(planned) => match planned.kind {
            database::types::sentinel::SentinelActionKind::Open => &mut tally.opened,
            database::types::sentinel::SentinelActionKind::Comment => &mut tally.commented,
            database::types::sentinel::SentinelActionKind::Reopen => &mut tally.reopened,
            database::types::sentinel::SentinelActionKind::Quiet => &mut tally.quieted,
            _ => unreachable!("only these kinds are suggested"),
        },
        Step::Waits(_) | Step::Started(_) => &mut tally.waiting,
        Step::Keep => &mut tally.kept,
        Step::ClosedNotPlanned => &mut tally.held,
        Step::Hold(hold) => {
            if let Some(limit) = hold.budget() {
                *refusals.entry(limit).or_insert(0) += 1;
            }
            &mut tally.held
        },
    };
    *counter += 1;
}

fn queue_recorded_if_changed(
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    kind: database::types::sentinel::SentinelActionKind,
    reason: Option<database::types::NonEmptyText>,
    issue: Option<database::queries::sentinel::IssueRef>,
    state: &mut CommitState,
    now: time::OffsetDateTime,
) {
    assert!(matches!(
        kind,
        database::types::sentinel::SentinelActionKind::Keep
            | database::types::sentinel::SentinelActionKind::Hold
    ));
    if kind == database::types::sentinel::SentinelActionKind::Hold {
        assert!(reason.is_some());
    }
    if let Some(latest) = state.latest.remove(fingerprint)
        && latest.status == database::types::sentinel::SentinelActionStatus::Recorded
        && latest.kind == kind
        && latest.reason == reason
    {
        state.action_slots.push(ActionSlot::Ready(Box::new(latest)));
        return;
    }
    state.pending_actions.push(PendingAction::Recorded(
        database::queries::sentinel::NewSentinelAction {
            fingerprint: fingerprint.clone(),
            kind,
            status: database::types::sentinel::SentinelActionStatus::Recorded,
            reason,
            issue,
            payload_json: None,
            grade: None,
            explained: false,
            created_at: now,
            completed_at: Some(now),
        },
    ));
    state.action_slots.push(ActionSlot::PendingInsert(fingerprint.clone()));
}

fn carry_out(
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    step: Step<'_>,
    state: &mut CommitState,
    issue: Option<database::queries::sentinel::IssueRef>,
    now: time::OffsetDateTime,
) {
    if let Some(waiting) = state.waiting.remove(fingerprint) {
        if let Step::Waits(planned) = step {
            let current = suggestions::Suggestion::from_action(waiting.clone())
                .is_some_and(|stored| !planned.write.replaces(&stored.write));
            if current {
                state.action_slots.push(ActionSlot::Ready(Box::new(waiting)));
            } else {
                state.action_slots.push(ActionSlot::PendingRefresh(waiting.id));
                state.pending_refreshes.push(PendingRefresh {
                    id: waiting.id,
                    fingerprint: waiting.fingerprint,
                    write: planned.write.clone(),
                    issue: planned.issue,
                });
            }
            return;
        }
        state.pending_withdrawals.push(waiting.id);
    }
    let hold = database::types::sentinel::SentinelActionKind::Hold;
    match step {
        Step::Suggest(planned) => {
            let explained = planned.explanation.map(|explanation| {
                suggestions::Explained::new(planned.write.audience, explanation.clone()).to_json()
            });
            if planned.kind != database::types::sentinel::SentinelActionKind::Quiet {
                state.pending_explanations.push(database::queries::sentinel::ReplaceExplanation {
                    fingerprint: fingerprint.clone(),
                    explanation: explained,
                });
            }
            state.pending_actions.push(PendingAction::Suggested {
                fingerprint: fingerprint.clone(),
                kind: planned.kind,
                issue: planned.issue,
                grade: planned.grade.map(crate::inbox::item::to_db),
                explained: planned.explanation.is_some(),
                created_at: now,
                write: planned.write.clone(),
            });
            state.action_slots.push(ActionSlot::PendingInsert(fingerprint.clone()));
        },
        Step::Waits(_) => unreachable!("a waiting step has its suggestion"),
        Step::Started(action) => {
            state.action_slots.push(ActionSlot::Ready(action));
        },
        Step::Keep => {
            let kind = database::types::sentinel::SentinelActionKind::Keep;
            queue_recorded_if_changed(fingerprint, kind, None, issue, state, now);
        },
        Step::ClosedNotPlanned => {
            let reason = non_empty("issue already closed as not planned");
            queue_recorded_if_changed(fingerprint, hold, reason, issue, state, now);
        },
        Step::Hold(reason) => {
            let reason = non_empty(&reason.to_string());
            queue_recorded_if_changed(fingerprint, hold, reason, issue, state, now);
        },
    }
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
        let payload: suggestions::SentinelWrite = match serde_json::from_value(raw_payload) {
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
        let paused = database::queries::sentinel::control(connection).await?.paused();
        Ok(LoadWriteJobOutcome::Ready {
            paused,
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

fn github_write_kind(
    action: &database::queries::sentinel::SentinelAction,
) -> sentinel::triage::SuggestionKind {
    let reopens = action.payload_json.as_ref().is_some_and(|payload| payload["op"] == "reopen");
    suggestion_kind(action.kind).unwrap_or(if reopens {
        sentinel::triage::SuggestionKind::Reopen
    } else {
        sentinel::triage::SuggestionKind::Open
    })
}

fn record_delivered(action: Option<&database::queries::sentinel::SentinelAction>) {
    if let Some(action) = action {
        crate::metrics::record_sentinel_github_write(
            github_write_kind(action),
            crate::metrics::SentinelWriteResult::Written,
        );
    }
}

pub async fn complete_github_open(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    issue: database::queries::sentinel::IssueRef,
) -> Result<(), database::Error> {
    let marked = pool
        .write(async move |connection| {
            let now = connection.now().get();
            let finding = database::queries::sentinel::apply_github_open(
                connection,
                &fingerprint,
                &issue,
                now,
            )
            .await?;
            if finding.is_none() {
                tracing::warn!(
                    action_id = *action_id,
                    fingerprint = fingerprint.as_str(),
                    "sentinel finding vanished before recording GitHub open"
                );
            }
            let marked = database::queries::sentinel::mark_action_succeeded(
                connection, action_id, &issue, now,
            )
            .await?;
            if marked.is_none() {
                tracing::warn!(
                    action_id = *action_id,
                    "sentinel open action was no longer enqueued when completing"
                );
            }
            Ok(marked)
        })
        .await?;
    record_delivered(marked.as_ref());
    Ok(())
}

pub async fn complete_github_comment(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    issue: database::queries::sentinel::IssueRef,
) -> Result<(), database::Error> {
    let marked = pool
        .write(async move |connection| {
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
            let marked = database::queries::sentinel::mark_action_succeeded(
                connection, action_id, &issue, now,
            )
            .await?;
            if marked.is_none() {
                tracing::warn!(
                    action_id = *action_id,
                    "sentinel comment action was no longer enqueued when completing"
                );
            }
            Ok(marked)
        })
        .await?;
    record_delivered(marked.as_ref());
    Ok(())
}

pub async fn complete_github_reopen(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    issue: database::queries::sentinel::IssueRef,
) -> Result<(), database::Error> {
    let marked = pool
        .write(async move |connection| {
            let now = connection.now().get();
            let finding =
                database::queries::sentinel::apply_github_reopen(connection, &fingerprint, now)
                    .await?;
            if finding.is_none() {
                tracing::warn!(
                    action_id = *action_id,
                    fingerprint = fingerprint.as_str(),
                    "sentinel finding missing or unlinked when recording GitHub reopen"
                );
            }
            let marked = database::queries::sentinel::mark_action_succeeded(
                connection, action_id, &issue, now,
            )
            .await?;
            if marked.is_none() {
                tracing::warn!(
                    action_id = *action_id,
                    "sentinel reopen action was no longer enqueued when completing"
                );
            }
            Ok(marked)
        })
        .await?;
    record_delivered(marked.as_ref());
    Ok(())
}

pub async fn complete_github_quiet(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    issue: database::queries::sentinel::IssueRef,
    closed: bool,
) -> Result<(), database::Error> {
    let marked = pool
        .write(async move |connection| {
            let now = connection.now().get();
            let Some(action) = database::queries::sentinel::mark_action_succeeded(
                connection, action_id, &issue, now,
            )
            .await?
            else {
                return Ok(None);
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
                return Ok(Some(action));
            };
            if closed
                && *row.absent_sweeps == 0
                && row.kind == database::types::sentinel::SentinelProbeKind::Alert
                && row.state == database::types::sentinel::SentinelFindingState::ClosedCompleted
            {
                webhook::retriage_after_close(connection, &row).await?;
            }
            Ok(Some(action))
        })
        .await?;
    record_delivered(marked.as_ref());
    Ok(())
}

pub async fn record_github_write_error(
    pool: &database::Pool,
    action_id: database::types::SentinelActionId,
    error_text: String,
    permanent: bool,
) -> Result<(), database::Error> {
    let updated = pool
        .write(async move |connection| {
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
            Ok(updated)
        })
        .await?;
    if let Some(refused) = updated.filter(|_| permanent) {
        crate::metrics::record_sentinel_github_write(
            github_write_kind(&refused),
            crate::metrics::SentinelWriteResult::Refused,
        );
    }
    Ok(())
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
