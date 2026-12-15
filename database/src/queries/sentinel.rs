use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const TRACKED_FINDINGS_MAX: u16 = 5_000;
pub const LIST_LIMIT_DEFAULT: u16 = 100;
pub const LIST_LIMIT_MAX: u16 = 256;
pub const SIGHTINGS_PER_FINDING_MAX: u16 = 50;
pub const ACTIONS_PER_FINDING_MAX: u16 = 100;

const SIGHTINGS_PRUNE_BATCH_MAX: u16 = 256;

const _: () = assert!(TRACKED_FINDINGS_MAX > 0);
const _: () = assert!(LIST_LIMIT_DEFAULT > 0);
const _: () = assert!(LIST_LIMIT_DEFAULT <= LIST_LIMIT_MAX);
const _: () = assert!(SIGHTINGS_PER_FINDING_MAX > 0);
const _: () = assert!(ACTIONS_PER_FINDING_MAX > 0);
const _: () = assert!(SIGHTINGS_PRUNE_BATCH_MAX > 0);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_findings, check_for_backend(diesel::pg::Pg))]
pub struct SentinelFinding {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub probe: crate::types::sentinel::SentinelProbeName,
    pub kind: crate::types::sentinel::SentinelProbeKind,
    pub subject: crate::types::sentinel::SentinelSubject,
    pub severity: crate::types::sentinel::SentinelSeverity,
    pub title: crate::types::sentinel::SentinelTitle,
    pub state: crate::types::sentinel::SentinelFindingState,
    pub issue_repo: Option<crate::types::sentinel::SentinelRepo>,
    pub issue_number: Option<crate::types::PositiveBigint>,
    pub issue_url: Option<crate::types::NonEmptyText>,
    pub issue_created_at: Option<time::OffsetDateTime>,
    pub issue_updated_at: Option<time::OffsetDateTime>,
    pub hold_reason: Option<crate::types::NonEmptyText>,
    pub mute_reason: Option<crate::types::NonEmptyText>,
    pub runbook: Option<crate::types::NonEmptyText>,
    pub evidence_json: serde_json::Value,
    pub first_seen: time::OffsetDateTime,
    pub last_seen: time::OffsetDateTime,
    pub absent_sweeps: crate::types::NonNegativeInteger,
    pub quiet_notified_at: Option<time::OffsetDateTime>,
    pub updated_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_sightings, check_for_backend(diesel::pg::Pg))]
pub struct SentinelSighting {
    pub id: crate::types::SentinelSightingId,
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub seen_at: time::OffsetDateTime,
    pub severity: crate::types::sentinel::SentinelSeverity,
    pub title: crate::types::sentinel::SentinelTitle,
    pub evidence_json: serde_json::Value,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_actions, check_for_backend(diesel::pg::Pg))]
pub struct SentinelAction {
    pub id: crate::types::SentinelActionId,
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub kind: crate::types::sentinel::SentinelActionKind,
    pub status: crate::types::sentinel::SentinelActionStatus,
    pub reason: Option<crate::types::NonEmptyText>,
    pub issue_repo: Option<crate::types::sentinel::SentinelRepo>,
    pub issue_number: Option<crate::types::PositiveBigint>,
    pub issue_url: Option<crate::types::NonEmptyText>,
    pub payload_json: Option<serde_json::Value>,
    pub error_message: Option<crate::types::NonEmptyText>,
    pub created_at: time::OffsetDateTime,
    pub completed_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertObservedFinding {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub probe: crate::types::sentinel::SentinelProbeName,
    pub kind: crate::types::sentinel::SentinelProbeKind,
    pub subject: crate::types::sentinel::SentinelSubject,
    pub severity: crate::types::sentinel::SentinelSeverity,
    pub title: crate::types::sentinel::SentinelTitle,
    pub state: crate::types::sentinel::SentinelFindingState,
    pub issue_repo: Option<crate::types::sentinel::SentinelRepo>,
    pub issue_number: Option<crate::types::PositiveBigint>,
    pub issue_url: Option<crate::types::NonEmptyText>,
    pub issue_created_at: Option<time::OffsetDateTime>,
    pub issue_updated_at: Option<time::OffsetDateTime>,
    pub hold_reason: Option<crate::types::NonEmptyText>,
    pub mute_reason: Option<crate::types::NonEmptyText>,
    pub runbook: Option<crate::types::NonEmptyText>,
    pub evidence_json: serde_json::Value,
    pub seen_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncGithubIssue {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub repo: crate::types::sentinel::SentinelRepo,
    pub number: crate::types::PositiveBigint,
    pub url: crate::types::NonEmptyText,
    pub state: crate::types::sentinel::SentinelFindingState,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSentinelAction {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub kind: crate::types::sentinel::SentinelActionKind,
    pub status: crate::types::sentinel::SentinelActionStatus,
    pub reason: Option<crate::types::NonEmptyText>,
    pub issue_repo: Option<crate::types::sentinel::SentinelRepo>,
    pub issue_number: Option<crate::types::PositiveBigint>,
    pub issue_url: Option<crate::types::NonEmptyText>,
    pub payload_json: Option<serde_json::Value>,
    pub created_at: time::OffsetDateTime,
    pub completed_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListFindingsFilter {
    pub state: Option<crate::types::sentinel::SentinelFindingState>,
    pub min_severity: Option<crate::types::sentinel::SentinelSeverity>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::sentinel_findings, check_for_backend(diesel::pg::Pg))]
struct AbsentCandidate {
    fingerprint: crate::types::sentinel::SentinelFingerprint,
    absent_sweeps: crate::types::NonNegativeInteger,
}

pub async fn list_tracked_findings(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<SentinelFinding>, crate::Error> {
    let limit = std::num::NonZeroU16::new(TRACKED_FINDINGS_MAX)
        .unwrap_or_else(|| unreachable!("TRACKED_FINDINGS_MAX is positive"));
    crate::schema::sentinel_findings::table
        .order((
            crate::schema::sentinel_findings::last_seen.desc(),
            crate::schema::sentinel_findings::fingerprint.asc(),
        ))
        .select(SentinelFinding::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn list_findings(
    connection: &mut crate::ReadConnection<'_>,
    filter: ListFindingsFilter,
    limit: std::num::NonZeroU16,
) -> Result<Vec<SentinelFinding>, crate::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(LIST_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    let mut query = crate::schema::sentinel_findings::table.into_boxed();
    if let Some(state) = filter.state {
        query = query.filter(crate::schema::sentinel_findings::state.eq(state));
    }
    if let Some(min_severity) = filter.min_severity {
        let allowed: Vec<crate::types::sentinel::SentinelSeverity> = match min_severity {
            crate::types::sentinel::SentinelSeverity::Info => vec![
                crate::types::sentinel::SentinelSeverity::Info,
                crate::types::sentinel::SentinelSeverity::Warning,
                crate::types::sentinel::SentinelSeverity::Critical,
            ],
            crate::types::sentinel::SentinelSeverity::Warning => vec![
                crate::types::sentinel::SentinelSeverity::Warning,
                crate::types::sentinel::SentinelSeverity::Critical,
            ],
            crate::types::sentinel::SentinelSeverity::Critical => {
                vec![crate::types::sentinel::SentinelSeverity::Critical]
            },
        };
        query = query.filter(crate::schema::sentinel_findings::severity.eq_any(allowed));
    }
    query
        .order((
            crate::schema::sentinel_findings::last_seen.desc(),
            crate::schema::sentinel_findings::fingerprint.asc(),
        ))
        .select(SentinelFinding::as_select())
        .load_up_to(connection, capped)
        .await
}

pub async fn get_finding(
    connection: &mut crate::ReadConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
) -> Result<Option<SentinelFinding>, crate::Error> {
    crate::schema::sentinel_findings::table
        .filter(crate::schema::sentinel_findings::fingerprint.eq(fingerprint))
        .select(SentinelFinding::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_finding_for_update(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
) -> Result<Option<SentinelFinding>, crate::Error> {
    crate::schema::sentinel_findings::table
        .filter(crate::schema::sentinel_findings::fingerprint.eq(fingerprint))
        .for_update()
        .select(SentinelFinding::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list_sightings_for_finding(
    connection: &mut crate::ReadConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
) -> Result<Vec<SentinelSighting>, crate::Error> {
    let limit = std::num::NonZeroU16::new(SIGHTINGS_PER_FINDING_MAX)
        .unwrap_or_else(|| unreachable!("SIGHTINGS_PER_FINDING_MAX is positive"));
    crate::schema::sentinel_sightings::table
        .filter(crate::schema::sentinel_sightings::fingerprint.eq(fingerprint))
        .order((
            crate::schema::sentinel_sightings::seen_at.desc(),
            crate::schema::sentinel_sightings::id.desc(),
        ))
        .select(SentinelSighting::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn list_actions_for_finding(
    connection: &mut crate::ReadConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
) -> Result<Vec<SentinelAction>, crate::Error> {
    let limit = std::num::NonZeroU16::new(ACTIONS_PER_FINDING_MAX)
        .unwrap_or_else(|| unreachable!("ACTIONS_PER_FINDING_MAX is positive"));
    crate::schema::sentinel_actions::table
        .filter(crate::schema::sentinel_actions::fingerprint.eq(fingerprint))
        .order((
            crate::schema::sentinel_actions::created_at.desc(),
            crate::schema::sentinel_actions::id.desc(),
        ))
        .select(SentinelAction::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn sync_github_issue(
    connection: &mut crate::WriteConnection<'_>,
    sync: &SyncGithubIssue,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    let Some(existing) = get_finding_for_update(connection, &sync.fingerprint).await? else {
        return Ok(None);
    };
    let next_state = match sync.state {
        crate::types::sentinel::SentinelFindingState::ClosedNotPlanned => {
            crate::types::sentinel::SentinelFindingState::ClosedNotPlanned
        },
        crate::types::sentinel::SentinelFindingState::ClosedCompleted => {
            crate::types::sentinel::SentinelFindingState::ClosedCompleted
        },
        crate::types::sentinel::SentinelFindingState::Open => match existing.state {
            crate::types::sentinel::SentinelFindingState::Quiet => {
                crate::types::sentinel::SentinelFindingState::Quiet
            },
            crate::types::sentinel::SentinelFindingState::Muted => {
                crate::types::sentinel::SentinelFindingState::Muted
            },
            crate::types::sentinel::SentinelFindingState::Held
            | crate::types::sentinel::SentinelFindingState::Open
            | crate::types::sentinel::SentinelFindingState::ClosedCompleted
            | crate::types::sentinel::SentinelFindingState::ClosedNotPlanned => {
                crate::types::sentinel::SentinelFindingState::Open
            },
        },
        other => other,
    };
    let next_hold_reason = if next_state == crate::types::sentinel::SentinelFindingState::Held {
        existing.hold_reason
    } else {
        None
    };
    let updated = diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq(&sync.fingerprint)),
    )
    .set((
        crate::schema::sentinel_findings::state.eq(next_state),
        crate::schema::sentinel_findings::issue_repo.eq(Some(&sync.repo)),
        crate::schema::sentinel_findings::issue_number.eq(Some(sync.number)),
        crate::schema::sentinel_findings::issue_url.eq(Some(&sync.url)),
        crate::schema::sentinel_findings::issue_created_at.eq(Some(sync.created_at)),
        crate::schema::sentinel_findings::issue_updated_at.eq(Some(sync.updated_at)),
        crate::schema::sentinel_findings::hold_reason.eq(next_hold_reason),
        crate::schema::sentinel_findings::updated_at.eq(now),
    ))
    .returning(SentinelFinding::as_returning())
    .get_one(connection)
    .await?;
    Ok(Some(updated))
}

pub async fn upsert_observed_finding(
    connection: &mut crate::WriteConnection<'_>,
    observed: &UpsertObservedFinding,
) -> Result<SentinelFinding, crate::Error> {
    let zero = crate::types::NonNegativeInteger::try_from(0)
        .unwrap_or_else(|_| unreachable!("0 is non-negative"));
    let no_quiet: Option<time::OffsetDateTime> = None;
    diesel::insert_into(crate::schema::sentinel_findings::table)
        .values((
            crate::schema::sentinel_findings::fingerprint.eq(&observed.fingerprint),
            crate::schema::sentinel_findings::probe.eq(&observed.probe),
            crate::schema::sentinel_findings::kind.eq(observed.kind),
            crate::schema::sentinel_findings::subject.eq(&observed.subject),
            crate::schema::sentinel_findings::severity.eq(observed.severity),
            crate::schema::sentinel_findings::title.eq(&observed.title),
            crate::schema::sentinel_findings::state.eq(observed.state),
            crate::schema::sentinel_findings::issue_repo.eq(observed.issue_repo.as_ref()),
            crate::schema::sentinel_findings::issue_number.eq(observed.issue_number),
            crate::schema::sentinel_findings::issue_url.eq(observed.issue_url.as_ref()),
            crate::schema::sentinel_findings::issue_created_at.eq(observed.issue_created_at),
            crate::schema::sentinel_findings::issue_updated_at.eq(observed.issue_updated_at),
            crate::schema::sentinel_findings::hold_reason.eq(observed.hold_reason.as_ref()),
            crate::schema::sentinel_findings::mute_reason.eq(observed.mute_reason.as_ref()),
            crate::schema::sentinel_findings::runbook.eq(observed.runbook.as_ref()),
            crate::schema::sentinel_findings::evidence_json.eq(&observed.evidence_json),
            crate::schema::sentinel_findings::first_seen.eq(observed.seen_at),
            crate::schema::sentinel_findings::last_seen.eq(observed.seen_at),
            crate::schema::sentinel_findings::absent_sweeps.eq(zero),
            crate::schema::sentinel_findings::quiet_notified_at.eq(no_quiet),
            crate::schema::sentinel_findings::updated_at.eq(observed.seen_at),
        ))
        .on_conflict(crate::schema::sentinel_findings::fingerprint)
        .do_update()
        .set((
            crate::schema::sentinel_findings::probe.eq(&observed.probe),
            crate::schema::sentinel_findings::kind.eq(observed.kind),
            crate::schema::sentinel_findings::subject.eq(&observed.subject),
            crate::schema::sentinel_findings::severity.eq(observed.severity),
            crate::schema::sentinel_findings::title.eq(&observed.title),
            crate::schema::sentinel_findings::state.eq(observed.state),
            crate::schema::sentinel_findings::issue_repo.eq(observed.issue_repo.as_ref()),
            crate::schema::sentinel_findings::issue_number.eq(observed.issue_number),
            crate::schema::sentinel_findings::issue_url.eq(observed.issue_url.as_ref()),
            crate::schema::sentinel_findings::issue_created_at.eq(observed.issue_created_at),
            crate::schema::sentinel_findings::issue_updated_at.eq(observed.issue_updated_at),
            crate::schema::sentinel_findings::hold_reason.eq(observed.hold_reason.as_ref()),
            crate::schema::sentinel_findings::mute_reason.eq(observed.mute_reason.as_ref()),
            crate::schema::sentinel_findings::runbook.eq(observed.runbook.as_ref()),
            crate::schema::sentinel_findings::evidence_json.eq(&observed.evidence_json),
            crate::schema::sentinel_findings::last_seen.eq(observed.seen_at),
            crate::schema::sentinel_findings::absent_sweeps.eq(zero),
            crate::schema::sentinel_findings::quiet_notified_at
                .eq(Option::<time::OffsetDateTime>::None),
            crate::schema::sentinel_findings::updated_at.eq(observed.seen_at),
        ))
        .returning(SentinelFinding::as_returning())
        .get_one(connection)
        .await
}

pub async fn increment_absent_sweeps(
    connection: &mut crate::WriteConnection<'_>,
    seen_fingerprints: &[crate::types::sentinel::SentinelFingerprint],
    failed_probes: &[crate::types::sentinel::SentinelProbeName],
    now: time::OffsetDateTime,
) -> Result<usize, crate::Error> {
    let limit = std::num::NonZeroU16::new(TRACKED_FINDINGS_MAX)
        .unwrap_or_else(|| unreachable!("TRACKED_FINDINGS_MAX is positive"));
    let candidates = crate::schema::sentinel_findings::table
        .filter(
            crate::schema::sentinel_findings::fingerprint
                .ne_all(seen_fingerprints)
                .and(crate::schema::sentinel_findings::probe.ne_all(failed_probes)),
        )
        .order(crate::schema::sentinel_findings::fingerprint.asc())
        .for_update()
        .select(AbsentCandidate::as_select())
        .load_up_to(connection, limit)
        .await?;
    let mut updated = 0_usize;
    for candidate in candidates {
        let next = crate::types::NonNegativeInteger::try_from(
            (*candidate.absent_sweeps).saturating_add(1),
        )
        .unwrap_or_else(|_| unreachable!("saturating_add(1) on non-negative i32 is non-negative"));
        let changed = diesel::update(
            crate::schema::sentinel_findings::table
                .filter(crate::schema::sentinel_findings::fingerprint.eq(&candidate.fingerprint)),
        )
        .set((
            crate::schema::sentinel_findings::absent_sweeps.eq(next),
            crate::schema::sentinel_findings::updated_at.eq(now),
        ))
        .execute_at_most_one(connection)
        .await?;
        if changed {
            updated += 1;
        }
    }
    Ok(updated)
}

pub async fn insert_sighting_bounded(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    seen_at: time::OffsetDateTime,
    severity: crate::types::sentinel::SentinelSeverity,
    title: &crate::types::sentinel::SentinelTitle,
    evidence_json: &serde_json::Value,
) -> Result<SentinelSighting, crate::Error> {
    let inserted = diesel::insert_into(crate::schema::sentinel_sightings::table)
        .values((
            crate::schema::sentinel_sightings::fingerprint.eq(fingerprint),
            crate::schema::sentinel_sightings::seen_at.eq(seen_at),
            crate::schema::sentinel_sightings::severity.eq(severity),
            crate::schema::sentinel_sightings::title.eq(title),
            crate::schema::sentinel_sightings::evidence_json.eq(evidence_json),
        ))
        .returning(SentinelSighting::as_returning())
        .get_one(connection)
        .await?;
    let keep = i64::from(SIGHTINGS_PER_FINDING_MAX);
    let prune_limit = std::num::NonZeroU16::new(SIGHTINGS_PRUNE_BATCH_MAX)
        .unwrap_or_else(|| unreachable!("SIGHTINGS_PRUNE_BATCH_MAX is positive"));
    let excess_ids: Vec<crate::types::SentinelSightingId> =
        crate::schema::sentinel_sightings::table
            .filter(crate::schema::sentinel_sightings::fingerprint.eq(fingerprint))
            .order((
                crate::schema::sentinel_sightings::seen_at.desc(),
                crate::schema::sentinel_sightings::id.desc(),
            ))
            .offset(keep)
            .select(crate::schema::sentinel_sightings::id)
            .load_up_to(connection, prune_limit)
            .await?;
    if !excess_ids.is_empty() {
        let deleted = diesel::delete(
            crate::schema::sentinel_sightings::table
                .filter(crate::schema::sentinel_sightings::id.eq_any(&excess_ids)),
        )
        .execute_at_most(connection, usize::from(SIGHTINGS_PRUNE_BATCH_MAX))
        .await?;
        assert!(deleted <= excess_ids.len());
    }
    Ok(inserted)
}

pub async fn insert_action(
    connection: &mut crate::WriteConnection<'_>,
    action: &NewSentinelAction,
) -> Result<SentinelAction, crate::Error> {
    let no_error: Option<&crate::types::NonEmptyText> = None;
    diesel::insert_into(crate::schema::sentinel_actions::table)
        .values((
            crate::schema::sentinel_actions::fingerprint.eq(&action.fingerprint),
            crate::schema::sentinel_actions::kind.eq(action.kind),
            crate::schema::sentinel_actions::status.eq(action.status),
            crate::schema::sentinel_actions::reason.eq(action.reason.as_ref()),
            crate::schema::sentinel_actions::issue_repo.eq(action.issue_repo.as_ref()),
            crate::schema::sentinel_actions::issue_number.eq(action.issue_number),
            crate::schema::sentinel_actions::issue_url.eq(action.issue_url.as_ref()),
            crate::schema::sentinel_actions::payload_json.eq(action.payload_json.as_ref()),
            crate::schema::sentinel_actions::error_message.eq(no_error),
            crate::schema::sentinel_actions::created_at.eq(action.created_at),
            crate::schema::sentinel_actions::completed_at.eq(action.completed_at),
        ))
        .returning(SentinelAction::as_returning())
        .get_one(connection)
        .await
}

pub async fn get_action(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::SentinelActionId,
) -> Result<Option<SentinelAction>, crate::Error> {
    crate::schema::sentinel_actions::table
        .filter(crate::schema::sentinel_actions::id.eq(id))
        .select(SentinelAction::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn find_pending_file_action(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
) -> Result<Option<SentinelAction>, crate::Error> {
    let kinds = [
        crate::types::sentinel::SentinelActionKind::Open,
        crate::types::sentinel::SentinelActionKind::FileIssue,
        crate::types::sentinel::SentinelActionKind::Reopen,
    ];
    crate::schema::sentinel_actions::table
        .filter(
            crate::schema::sentinel_actions::fingerprint
                .eq(fingerprint)
                .and(
                    crate::schema::sentinel_actions::status
                        .eq(crate::types::sentinel::SentinelActionStatus::Enqueued),
                )
                .and(crate::schema::sentinel_actions::kind.eq_any(kinds)),
        )
        .order((
            crate::schema::sentinel_actions::created_at.desc(),
            crate::schema::sentinel_actions::id.desc(),
        ))
        .select(SentinelAction::as_select())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await
        .map(|mut rows| rows.pop())
}

pub async fn mark_action_succeeded(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SentinelActionId,
    issue_repo: Option<&crate::types::sentinel::SentinelRepo>,
    issue_number: Option<crate::types::PositiveBigint>,
    issue_url: Option<&crate::types::NonEmptyText>,
    completed_at: time::OffsetDateTime,
) -> Result<Option<SentinelAction>, crate::Error> {
    diesel::update(
        crate::schema::sentinel_actions::table.filter(crate::schema::sentinel_actions::id.eq(id)),
    )
    .set((
        crate::schema::sentinel_actions::status
            .eq(crate::types::sentinel::SentinelActionStatus::Succeeded),
        crate::schema::sentinel_actions::issue_repo.eq(issue_repo),
        crate::schema::sentinel_actions::issue_number.eq(issue_number),
        crate::schema::sentinel_actions::issue_url.eq(issue_url),
        crate::schema::sentinel_actions::error_message
            .eq(Option::<crate::types::NonEmptyText>::None),
        crate::schema::sentinel_actions::completed_at.eq(Some(completed_at)),
    ))
    .returning(SentinelAction::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn record_action_error(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SentinelActionId,
    error_text: &str,
    permanent: bool,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelAction>, crate::Error> {
    let message = crate::types::NonEmptyText::try_from(crate::queries::cut(error_text, 1024))
        .unwrap_or_else(|_| unreachable!("cut always produces non-empty text without NUL"));
    let (status, completed_at) = if permanent {
        (crate::types::sentinel::SentinelActionStatus::Failed, Some(now))
    } else {
        (crate::types::sentinel::SentinelActionStatus::Enqueued, None)
    };
    diesel::update(
        crate::schema::sentinel_actions::table.filter(crate::schema::sentinel_actions::id.eq(id)),
    )
    .set((
        crate::schema::sentinel_actions::status.eq(status),
        crate::schema::sentinel_actions::error_message.eq(Some(&message)),
        crate::schema::sentinel_actions::completed_at.eq(completed_at),
    ))
    .returning(SentinelAction::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn apply_github_open(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    repo: &crate::types::sentinel::SentinelRepo,
    number: crate::types::PositiveBigint,
    url: &crate::types::NonEmptyText,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq(fingerprint)),
    )
    .set((
        crate::schema::sentinel_findings::state
            .eq(crate::types::sentinel::SentinelFindingState::Open),
        crate::schema::sentinel_findings::issue_repo.eq(Some(repo)),
        crate::schema::sentinel_findings::issue_number.eq(Some(number)),
        crate::schema::sentinel_findings::issue_url.eq(Some(url)),
        crate::schema::sentinel_findings::issue_created_at.eq(Some(now)),
        crate::schema::sentinel_findings::issue_updated_at.eq(Some(now)),
        crate::schema::sentinel_findings::hold_reason
            .eq(Option::<crate::types::NonEmptyText>::None),
        crate::schema::sentinel_findings::quiet_notified_at
            .eq(Option::<time::OffsetDateTime>::None),
        crate::schema::sentinel_findings::updated_at.eq(now),
    ))
    .returning(SentinelFinding::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn apply_github_comment(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq(fingerprint)),
    )
    .set((
        crate::schema::sentinel_findings::issue_updated_at.eq(Some(now)),
        crate::schema::sentinel_findings::updated_at.eq(now),
    ))
    .returning(SentinelFinding::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn apply_github_reopen(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq(fingerprint)),
    )
    .set((
        crate::schema::sentinel_findings::state
            .eq(crate::types::sentinel::SentinelFindingState::Open),
        crate::schema::sentinel_findings::issue_updated_at.eq(Some(now)),
        crate::schema::sentinel_findings::hold_reason
            .eq(Option::<crate::types::NonEmptyText>::None),
        crate::schema::sentinel_findings::quiet_notified_at
            .eq(Option::<time::OffsetDateTime>::None),
        crate::schema::sentinel_findings::updated_at.eq(now),
    ))
    .returning(SentinelFinding::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn apply_github_quiet(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    closed: bool,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    let state = if closed {
        crate::types::sentinel::SentinelFindingState::ClosedCompleted
    } else {
        crate::types::sentinel::SentinelFindingState::Quiet
    };
    diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq(fingerprint)),
    )
    .set((
        crate::schema::sentinel_findings::state.eq(state),
        crate::schema::sentinel_findings::quiet_notified_at.eq(Some(now)),
        crate::schema::sentinel_findings::issue_updated_at.eq(Some(now)),
        crate::schema::sentinel_findings::updated_at.eq(now),
    ))
    .returning(SentinelFinding::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn mute_finding(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    reason: &crate::types::NonEmptyText,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq(fingerprint)),
    )
    .set((
        crate::schema::sentinel_findings::state
            .eq(crate::types::sentinel::SentinelFindingState::Muted),
        crate::schema::sentinel_findings::mute_reason.eq(Some(reason)),
        crate::schema::sentinel_findings::hold_reason
            .eq(Option::<crate::types::NonEmptyText>::None),
        crate::schema::sentinel_findings::updated_at.eq(now),
    ))
    .returning(SentinelFinding::as_returning())
    .get_at_most_one(connection)
    .await
}

#[cfg(test)]
mod tests {
    fn fingerprint(hex: &str) -> crate::types::sentinel::SentinelFingerprint {
        hex.parse().unwrap()
    }

    fn probe(name: &str) -> crate::types::sentinel::SentinelProbeName {
        name.parse().unwrap()
    }

    fn subject(text: &str) -> crate::types::sentinel::SentinelSubject {
        text.parse().unwrap()
    }

    fn title(text: &str) -> crate::types::sentinel::SentinelTitle {
        text.parse().unwrap()
    }

    #[tokio::test]
    async fn sightings_are_bounded_and_absent_sweeps_skip_seen_and_failed_probes() {
        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let fp_a = fingerprint("0123456789abcdef");
        let fp_b = fingerprint("fedcba9876543210");
        let fp_c = fingerprint("1111222233334444");
        let probe_a = probe("probe-a");
        let probe_b = probe("probe-b");
        let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();

        crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                for (fp, p, sev) in [
                    (
                        fp_a.clone(),
                        probe_a.clone(),
                        crate::types::sentinel::SentinelSeverity::Warning,
                    ),
                    (
                        fp_b.clone(),
                        probe_a.clone(),
                        crate::types::sentinel::SentinelSeverity::Critical,
                    ),
                    (fp_c.clone(), probe_b.clone(), crate::types::sentinel::SentinelSeverity::Info),
                ] {
                    let row = crate::queries::sentinel::UpsertObservedFinding {
                        fingerprint: fp,
                        probe: p,
                        kind: crate::types::sentinel::SentinelProbeKind::Alert,
                        subject: subject("garimpo"),
                        severity: sev,
                        title: title("alert firing"),
                        state: crate::types::sentinel::SentinelFindingState::Held,
                        issue_repo: None,
                        issue_number: None,
                        issue_url: None,
                        issue_created_at: None,
                        issue_updated_at: None,
                        hold_reason: Some(
                            crate::types::NonEmptyText::try_from("budget".to_owned()).unwrap(),
                        ),
                        mute_reason: None,
                        runbook: None,
                        evidence_json: serde_json::json!({ "kind": "alert" }),
                        seen_at: now,
                    };
                    drop(
                        crate::queries::sentinel::upsert_observed_finding(connection, &row).await?,
                    );
                }

                for step in 0..=crate::queries::sentinel::SIGHTINGS_PER_FINDING_MAX + 5 {
                    let at = now + time::Duration::seconds(i64::from(step));
                    drop(
                        crate::queries::sentinel::insert_sighting_bounded(
                            connection,
                            &fp_a,
                            at,
                            crate::types::sentinel::SentinelSeverity::Warning,
                            &title("alert firing"),
                            &serde_json::json!({ "step": step }),
                        )
                        .await?,
                    );
                }

                let incremented = crate::queries::sentinel::increment_absent_sweeps(
                    connection,
                    std::slice::from_ref(&fp_a),
                    std::slice::from_ref(&probe_b),
                    now + time::Duration::minutes(15),
                )
                .await?;
                assert_eq!(incremented, 1);
                Ok(())
            }),
        )
        .await
        .unwrap();

        let (sightings, finding_a, finding_b, finding_c) = Box::pin(crate::within(
            crate::Budget::of(1),
            pool.read(async move |connection| {
                let sightings =
                    crate::queries::sentinel::list_sightings_for_finding(connection, &fp_a).await?;
                let a = crate::queries::sentinel::get_finding(connection, &fp_a).await?.unwrap();
                let b = crate::queries::sentinel::get_finding(connection, &fp_b).await?.unwrap();
                let c = crate::queries::sentinel::get_finding(connection, &fp_c).await?.unwrap();
                Ok((sightings, a, b, c))
            }),
        ))
        .await
        .unwrap();

        assert_eq!(
            sightings.len(),
            usize::from(crate::queries::sentinel::SIGHTINGS_PER_FINDING_MAX)
        );
        assert_eq!(*finding_a.absent_sweeps, 0);
        assert_eq!(*finding_b.absent_sweeps, 1);
        assert_eq!(*finding_c.absent_sweeps, 0);
    }
}
