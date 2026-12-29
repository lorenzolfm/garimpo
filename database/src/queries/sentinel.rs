use crate::Run as _;
use diesel::expression::IntoSql as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const TRACKED_FINDINGS_MAX: u16 = 5_000;
pub const LIST_LIMIT_DEFAULT: u16 = 100;
pub const LIST_LIMIT_MAX: u16 = 256;
pub const SIGHTINGS_PER_FINDING_MAX: u16 = 50;
pub const ACTIONS_PER_FINDING_MAX: u16 = 100;
pub const SUGGESTIONS_COUNTED_MAX: u16 = 3_600;
pub const FINDING_STATES: u16 = 6;
pub const PROJECTS_MAX: u16 = 1_024;
pub const BATCH_ITEMS_MAX: usize = 65_536;

const SIGHTINGS_PRUNE_BATCH_MAX: u16 = 256;

const _: () = assert!(TRACKED_FINDINGS_MAX > 0);
const _: () = assert!(LIST_LIMIT_DEFAULT > 0);
const _: () = assert!(LIST_LIMIT_DEFAULT <= LIST_LIMIT_MAX);
const _: () = assert!(LIST_LIMIT_MAX < u16::MAX);
const _: () = assert!(SIGHTINGS_PER_FINDING_MAX > 0);
const _: () = assert!(ACTIONS_PER_FINDING_MAX > 0);
const _: () = assert!(SIGHTINGS_PRUNE_BATCH_MAX > 0);
#[expect(clippy::as_conversions, reason = "u16 widens to usize and u64, as `From` isn't const")]
const _: () = {
    assert!(BATCH_ITEMS_MAX >= TRACKED_FINDINGS_MAX as usize);
    assert!(BATCH_ITEMS_MAX.is_multiple_of(LIST_LIMIT_MAX as usize));
    assert!((SIGHTINGS_PRUNE_BATCH_MAX as u64) * (LIST_LIMIT_MAX as u64) <= i64::MAX as u64);
    assert!(
        (SIGHTINGS_PER_FINDING_MAX as u64) + (SIGHTINGS_PRUNE_BATCH_MAX as u64) <= i64::MAX as u64
    );
};

diesel::infix_operator!(
    PlusNonNegativeInteger,
    " + ",
    crate::schema::sql_types::NonNegativeInteger,
    backend: diesel::pg::Pg
);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_findings)]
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
    pub snoozed_until: Option<time::OffsetDateTime>,
    pub active_since: time::OffsetDateTime,
    pub stopped: bool,
    came_back_at: Vec<Option<time::OffsetDateTime>>,
}

impl SentinelFinding {
    #[must_use]
    pub fn times_it_came_back_since(&self, since: time::OffsetDateTime) -> u32 {
        let times = self.came_back_at.iter().flatten().filter(|at| **at > since).count();
        u32::try_from(times).unwrap_or(u32::MAX)
    }

    #[must_use]
    pub fn issue_ref(&self) -> Option<IssueRef> {
        Some(IssueRef {
            repo: self.issue_repo.clone()?,
            number: self.issue_number?,
            url: self.issue_url.clone()?,
        })
    }

    #[must_use]
    pub fn issue_link(&self) -> Option<IssueLink> {
        Some(IssueLink {
            reference: self.issue_ref()?,
            created_at: self.issue_created_at?,
            updated_at: self.issue_updated_at?,
        })
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_findings)]
pub struct TrackedFindingRow {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub probe: crate::types::sentinel::SentinelProbeName,
    pub subject: crate::types::sentinel::SentinelSubject,
    pub severity: crate::types::sentinel::SentinelSeverity,
    pub title: crate::types::sentinel::SentinelTitle,
    pub state: crate::types::sentinel::SentinelFindingState,
    pub mute_reason: Option<crate::types::NonEmptyText>,
    pub last_seen: time::OffsetDateTime,
    pub absent_sweeps: crate::types::NonNegativeInteger,
    pub quiet_notified_at: Option<time::OffsetDateTime>,
    pub snoozed_until: Option<time::OffsetDateTime>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_sightings)]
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
#[diesel(table_name = crate::schema::sentinel_actions)]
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
pub struct IssueRef {
    pub repo: crate::types::sentinel::SentinelRepo,
    pub number: crate::types::PositiveBigint,
    pub url: crate::types::NonEmptyText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueLink {
    pub reference: IssueRef,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GithubIssueState {
    Open,
    ClosedCompleted,
    ClosedNotPlanned,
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
    pub issue: Option<IssueLink>,
    pub hold_reason: Option<crate::types::NonEmptyText>,
    pub mute_reason: Option<crate::types::NonEmptyText>,
    pub runbook: Option<crate::types::NonEmptyText>,
    pub evidence_json: serde_json::Value,
    pub seen_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncGithubIssue {
    pub issue: IssueLink,
    pub state: GithubIssueState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSentinelSighting {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub seen_at: time::OffsetDateTime,
    pub severity: crate::types::sentinel::SentinelSeverity,
    pub title: crate::types::sentinel::SentinelTitle,
    pub evidence_json: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSentinelAction {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub kind: crate::types::sentinel::SentinelActionKind,
    pub status: crate::types::sentinel::SentinelActionStatus,
    pub reason: Option<crate::types::NonEmptyText>,
    pub issue: Option<IssueRef>,
    pub payload_json: Option<serde_json::Value>,
    pub grade: Option<crate::types::inbox::InboxGrade>,
    pub explained: bool,
    pub created_at: time::OffsetDateTime,
    pub completed_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingsCursor {
    pub last_seen: time::OffsetDateTime,
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListFindingsFilter {
    pub state: Option<crate::types::sentinel::SentinelFindingState>,
    pub min_severity: Option<crate::types::sentinel::SentinelSeverity>,
    pub suggested_only: bool,
    pub after: Option<FindingsCursor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingsPage {
    pub findings: Vec<SentinelFinding>,
    pub next: Option<FindingsCursor>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::sentinel_findings)]
struct FingerprintRow {
    fingerprint: crate::types::sentinel::SentinelFingerprint,
}

pub async fn list_tracked_findings(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<TrackedFindingRow>, crate::Error> {
    let limit = std::num::NonZeroU16::new(TRACKED_FINDINGS_MAX)
        .unwrap_or_else(|| unreachable!("TRACKED_FINDINGS_MAX is positive"));
    let priority_states = [
        crate::types::sentinel::SentinelFindingState::Muted,
        crate::types::sentinel::SentinelFindingState::Open,
    ];
    let priority = diesel::dsl::case_when(
        crate::schema::sentinel_findings::state.eq_any(priority_states),
        0_i16.into_sql::<diesel::sql_types::SmallInt>(),
    )
    .otherwise(1_i16.into_sql::<diesel::sql_types::SmallInt>());
    crate::schema::sentinel_findings::table
        .order((
            priority.asc(),
            crate::schema::sentinel_findings::last_seen.desc(),
            crate::schema::sentinel_findings::fingerprint.asc(),
        ))
        .select(TrackedFindingRow::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn list_findings(
    connection: &mut crate::ReadConnection<'_>,
    filter: &ListFindingsFilter,
    limit: std::num::NonZeroU16,
) -> Result<FindingsPage, crate::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(LIST_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    let suggested = waiting_suggestions().select(crate::schema::sentinel_actions::fingerprint);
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
    if filter.suggested_only {
        query = query.filter(crate::schema::sentinel_findings::fingerprint.eq_any(suggested));
    }
    if let Some(after) = &filter.after {
        let older = crate::schema::sentinel_findings::last_seen.lt(after.last_seen);
        let tied = crate::schema::sentinel_findings::last_seen.eq(after.last_seen);
        let later_fingerprint =
            crate::schema::sentinel_findings::fingerprint.gt(&after.fingerprint);
        query = query.filter(older.or(tied.and(later_fingerprint)));
    }
    let with_lookahead = capped
        .checked_add(1)
        .unwrap_or_else(|| unreachable!("LIST_LIMIT_MAX leaves room for lookahead"));
    let mut rows = query
        .order((
            crate::schema::sentinel_findings::last_seen.desc(),
            crate::schema::sentinel_findings::fingerprint.asc(),
        ))
        .select(SentinelFinding::as_select())
        .load_up_to(connection, with_lookahead)
        .await?;
    let next = if rows.len() == usize::from(with_lookahead.get()) {
        rows.truncate(usize::from(capped.get()));
        let last = rows.last().unwrap_or_else(|| unreachable!("page limit is nonzero"));
        Some(FindingsCursor { last_seen: last.last_seen, fingerprint: last.fingerprint.clone() })
    } else {
        None
    };
    assert!(rows.len() <= usize::from(capped.get()));
    Ok(FindingsPage { findings: rows, next })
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

fn unique_sorted<T: Ord + Clone>(items: &[T]) -> Vec<T> {
    let unique: Vec<T> =
        items.iter().cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    assert!(unique.len() <= items.len());
    if !items.is_empty() {
        assert_ne!(unique.len(), 0);
    }
    unique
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

pub async fn get_findings_for_update(
    connection: &mut crate::WriteConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<SentinelFinding>, crate::Error> {
    assert!(
        fingerprints.len() <= BATCH_ITEMS_MAX,
        "get_findings_for_update batch size {} exceeds {BATCH_ITEMS_MAX}",
        fingerprints.len()
    );
    if fingerprints.is_empty() {
        return Ok(Vec::new());
    }
    let unique = unique_sorted(fingerprints);
    let mut rows = Vec::with_capacity(unique.len());
    for chunk in unique.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let rows_max = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let locked = crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq_any(chunk))
            .order(crate::schema::sentinel_findings::fingerprint.asc())
            .for_update()
            .select(SentinelFinding::as_select())
            .load_at_most(connection, rows_max)
            .await?;
        rows.extend(locked);
    }
    assert!(rows.len() <= unique.len());
    Ok(rows)
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::sentinel_sightings)]
pub struct LatestSighting {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub id: crate::types::SentinelSightingId,
}

pub async fn latest_sightings(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
    limit: std::num::NonZeroU16,
) -> Result<Vec<LatestSighting>, crate::Error> {
    crate::schema::sentinel_sightings::table
        .filter(crate::schema::sentinel_sightings::fingerprint.eq_any(fingerprints))
        .distinct_on(crate::schema::sentinel_sightings::fingerprint)
        .order((
            crate::schema::sentinel_sightings::fingerprint.asc(),
            crate::schema::sentinel_sightings::id.desc(),
        ))
        .select(LatestSighting::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn findings_by_fingerprint(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
    limit: std::num::NonZeroU16,
) -> Result<Vec<SentinelFinding>, crate::Error> {
    crate::schema::sentinel_findings::table
        .filter(crate::schema::sentinel_findings::fingerprint.eq_any(fingerprints))
        .order(crate::schema::sentinel_findings::fingerprint.asc())
        .select(SentinelFinding::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn metric_findings_to_settle(
    connection: &mut crate::ReadConnection<'_>,
    observed: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<SentinelFinding>, crate::Error> {
    let limit = std::num::NonZeroU16::new(TRACKED_FINDINGS_MAX)
        .unwrap_or_else(|| unreachable!("TRACKED_FINDINGS_MAX is positive"));
    let waits_for_someone = crate::schema::sentinel_findings::stopped.eq(false).and(
        crate::schema::sentinel_findings::state.eq_any([
            crate::types::sentinel::SentinelFindingState::Held,
            crate::types::sentinel::SentinelFindingState::ClosedCompleted,
        ]),
    );
    crate::schema::sentinel_findings::table
        .filter(
            crate::schema::sentinel_findings::kind
                .eq(crate::types::sentinel::SentinelProbeKind::Metric)
                .and(
                    crate::schema::sentinel_findings::fingerprint
                        .eq_any(observed)
                        .or(waits_for_someone),
                ),
        )
        .order((
            crate::schema::sentinel_findings::last_seen.desc(),
            crate::schema::sentinel_findings::fingerprint.asc(),
        ))
        .select(SentinelFinding::as_select())
        .load_up_to(connection, limit)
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

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_explanations)]
pub struct StoredExplanation {
    pub explanation_json: serde_json::Value,
    pub explained_at: time::OffsetDateTime,
}

pub async fn explanation_of(
    connection: &mut crate::ReadConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
) -> Result<Option<StoredExplanation>, crate::Error> {
    crate::schema::sentinel_explanations::table
        .filter(crate::schema::sentinel_explanations::fingerprint.eq(fingerprint))
        .select(StoredExplanation::as_select())
        .load_at_most_one(connection)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceExplanation {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub explanation: Option<serde_json::Value>,
}

pub async fn replace_explanations(
    connection: &mut crate::WriteConnection<'_>,
    updates: &[ReplaceExplanation],
) -> Result<(), crate::Error> {
    assert!(
        updates.len() <= BATCH_ITEMS_MAX,
        "replace_explanations batch size {} exceeds {BATCH_ITEMS_MAX}",
        updates.len()
    );
    if updates.is_empty() {
        return Ok(());
    }
    let mut to_delete = Vec::new();
    let mut to_upsert = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for update in updates {
        assert!(
            seen.insert(&update.fingerprint),
            "replace_explanations received duplicate fingerprint"
        );
        match &update.explanation {
            Some(explanation) => to_upsert.push((&update.fingerprint, explanation)),
            None => to_delete.push(&update.fingerprint),
        }
    }
    to_delete.sort_unstable();
    to_upsert.sort_by_key(|(fingerprint, _)| *fingerprint);
    for chunk in to_delete.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let deleted = diesel::delete(
            crate::schema::sentinel_explanations::table
                .filter(crate::schema::sentinel_explanations::fingerprint.eq_any(chunk)),
        )
        .execute_at_most(connection, chunk.len())
        .await?;
        assert!(deleted <= chunk.len());
    }
    if !to_upsert.is_empty() {
        let now = connection.now().get();
        for chunk in to_upsert.chunks(usize::from(LIST_LIMIT_MAX)) {
            assert_ne!(chunk.len(), 0);
            assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
            let values: Vec<_> = chunk
                .iter()
                .map(|(fingerprint, explanation)| {
                    (
                        crate::schema::sentinel_explanations::fingerprint.eq(*fingerprint),
                        crate::schema::sentinel_explanations::explanation_json.eq(*explanation),
                        crate::schema::sentinel_explanations::explained_at.eq(now),
                    )
                })
                .collect();
            diesel::insert_into(crate::schema::sentinel_explanations::table)
                .values(values)
                .on_conflict(crate::schema::sentinel_explanations::fingerprint)
                .do_update()
                .set((
                    crate::schema::sentinel_explanations::explanation_json.eq(
                        diesel::upsert::excluded(
                            crate::schema::sentinel_explanations::explanation_json,
                        ),
                    ),
                    crate::schema::sentinel_explanations::explained_at.eq(
                        diesel::upsert::excluded(
                            crate::schema::sentinel_explanations::explained_at,
                        ),
                    ),
                ))
                .execute_exact(connection, chunk.len())
                .await?;
        }
    }
    Ok(())
}

#[cfg(feature = "testing")]
pub async fn replace_explanation(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    explanation: Option<&serde_json::Value>,
) -> Result<(), crate::Error> {
    let update =
        ReplaceExplanation { fingerprint: fingerprint.clone(), explanation: explanation.cloned() };
    replace_explanations(connection, std::slice::from_ref(&update)).await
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

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_actions)]
pub struct SuggestionMade {
    pub kind: crate::types::sentinel::SentinelActionKind,
    pub status: crate::types::sentinel::SentinelActionStatus,
    pub target_repo: Option<crate::types::sentinel::SentinelRepo>,
    pub grade: Option<crate::types::inbox::InboxGrade>,
    pub created_at: time::OffsetDateTime,
    pub explained_at: Option<time::OffsetDateTime>,
}

pub async fn suggestions_since(
    connection: &mut crate::ReadConnection<'_>,
    since: time::OffsetDateTime,
) -> Result<Vec<SuggestionMade>, crate::Error> {
    let limit = std::num::NonZeroU16::new(SUGGESTIONS_COUNTED_MAX)
        .unwrap_or_else(|| unreachable!("SUGGESTIONS_COUNTED_MAX is positive"));
    let kinds = [
        crate::types::sentinel::SentinelActionKind::Open,
        crate::types::sentinel::SentinelActionKind::Comment,
        crate::types::sentinel::SentinelActionKind::Reopen,
        crate::types::sentinel::SentinelActionKind::Quiet,
    ];
    crate::schema::sentinel_actions::table
        .filter(crate::schema::sentinel_actions::kind.eq_any(kinds))
        .filter(crate::schema::sentinel_actions::created_at.gt(since))
        .order(crate::schema::sentinel_actions::created_at.desc())
        .select(SuggestionMade::as_select())
        .load_up_to(connection, limit)
        .await
}

fn waiting_suggestions<'query>()
-> crate::schema::sentinel_actions::BoxedQuery<'query, diesel::pg::Pg> {
    crate::schema::sentinel_actions::table
        .filter(
            crate::schema::sentinel_actions::status
                .eq(crate::types::sentinel::SentinelActionStatus::Suggested),
        )
        .filter(crate::schema::sentinel_actions::completed_at.is_null())
        .into_boxed()
}

pub async fn list_waiting_suggestions(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<SentinelAction>, crate::Error> {
    let limit = std::num::NonZeroU16::new(TRACKED_FINDINGS_MAX)
        .unwrap_or_else(|| unreachable!("TRACKED_FINDINGS_MAX is positive"));
    waiting_suggestions()
        .order(crate::schema::sentinel_actions::id.asc())
        .select(SentinelAction::as_select())
        .load_up_to(connection, limit)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_actions)]
pub struct WaitingKind {
    pub id: crate::types::SentinelActionId,
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub kind: crate::types::sentinel::SentinelActionKind,
}

pub async fn list_waiting_kinds(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<WaitingKind>, crate::Error> {
    let limit = std::num::NonZeroU16::new(TRACKED_FINDINGS_MAX)
        .unwrap_or_else(|| unreachable!("TRACKED_FINDINGS_MAX is positive"));
    waiting_suggestions()
        .order(crate::schema::sentinel_actions::id.asc())
        .select(WaitingKind::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn waiting_suggestions_for(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<SentinelAction>, crate::Error> {
    let limit = std::num::NonZeroU16::new(LIST_LIMIT_MAX)
        .unwrap_or_else(|| unreachable!("LIST_LIMIT_MAX is positive"));
    assert!(fingerprints.len() <= usize::from(LIST_LIMIT_MAX));
    waiting_suggestions()
        .filter(crate::schema::sentinel_actions::fingerprint.eq_any(fingerprints))
        .order(crate::schema::sentinel_actions::id.asc())
        .select(SentinelAction::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn latest_actions_for(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<SentinelAction>, crate::Error> {
    assert!(
        fingerprints.len() <= BATCH_ITEMS_MAX,
        "latest_actions_for batch size {} exceeds {BATCH_ITEMS_MAX}",
        fingerprints.len()
    );
    if fingerprints.is_empty() {
        return Ok(Vec::new());
    }
    let unique = unique_sorted(fingerprints);
    let mut rows = Vec::with_capacity(unique.len());
    for chunk in unique.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let rows_max = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let latest = crate::schema::sentinel_actions::table
            .filter(crate::schema::sentinel_actions::fingerprint.eq_any(chunk))
            .distinct_on(crate::schema::sentinel_actions::fingerprint)
            .order((
                crate::schema::sentinel_actions::fingerprint.asc(),
                crate::schema::sentinel_actions::created_at.desc(),
                crate::schema::sentinel_actions::id.desc(),
            ))
            .select(SentinelAction::as_select())
            .load_at_most(connection, rows_max)
            .await?;
        rows.extend(latest);
    }
    assert!(rows.len() <= unique.len());
    Ok(rows)
}

macro_rules! update_action_in_status {
    ($connection:expr, $id:expr, $expected_status:expr, $changes:expr $(,)?) => {
        diesel::update(
            crate::schema::sentinel_actions::table.filter(
                crate::schema::sentinel_actions::id
                    .eq($id)
                    .and(crate::schema::sentinel_actions::status.eq($expected_status)),
            ),
        )
        .set($changes)
        .returning(SentinelAction::as_returning())
        .get_at_most_one($connection)
        .await
    };
}

pub async fn queue_suggestion(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SentinelActionId,
    payload: &serde_json::Value,
) -> Result<Option<SentinelAction>, crate::Error> {
    update_action_in_status!(
        connection,
        id,
        crate::types::sentinel::SentinelActionStatus::Suggested,
        (
            crate::schema::sentinel_actions::status
                .eq(crate::types::sentinel::SentinelActionStatus::Enqueued),
            crate::schema::sentinel_actions::payload_json.eq(Some(payload)),
        ),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshSuggestion {
    pub id: crate::types::SentinelActionId,
    pub payload_json: serde_json::Value,
    pub issue: Option<IssueRef>,
}

struct RefreshSuggestions<'a> {
    ids: &'a [crate::types::SentinelActionId],
    payloads: &'a [serde_json::Value],
    issue_repos: &'a [Option<crate::types::sentinel::SentinelRepo>],
    issue_numbers: &'a [Option<crate::types::PositiveBigint>],
    issue_urls: &'a [Option<crate::types::NonEmptyText>],
    returning: diesel::dsl::AsSelect<SentinelAction, diesel::pg::Pg>,
}

impl database_runtime::WritableCte for RefreshSuggestions<'_> {
    const WRITE: database_runtime::CteWrite = database_runtime::CteWrite::Update;
}

impl diesel::query_builder::QueryId for RefreshSuggestions<'_> {
    type QueryId = RefreshSuggestions<'static>;

    const HAS_STATIC_QUERY_ID: bool = true;
}

impl diesel::query_builder::Query for RefreshSuggestions<'_> {
    type SqlType = diesel::dsl::AsSelect<SentinelAction, diesel::pg::Pg>;
}

impl diesel::query_builder::QueryFragment<diesel::pg::Pg> for RefreshSuggestions<'_> {
    fn walk_ast<'b>(
        &'b self,
        mut out: diesel::query_builder::AstPass<'_, 'b, diesel::pg::Pg>,
    ) -> diesel::QueryResult<()> {
        assert_ne!(self.ids.len(), 0);
        assert_eq!(self.payloads.len(), self.ids.len());
        assert_eq!(self.issue_repos.len(), self.ids.len());
        assert_eq!(self.issue_numbers.len(), self.ids.len());
        assert_eq!(self.issue_urls.len(), self.ids.len());
        out.push_sql(
            "WITH updates AS (\
             SELECT id, payload_json, issue_repo, issue_number, issue_url FROM unnest(",
        );
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::BigInt>,
            [crate::types::SentinelActionId],
        >(self.ids)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::Jsonb>,
            [serde_json::Value],
        >(self.payloads)?;
        out.push_sql(", ");
        out.push_bind_param::<diesel::sql_types::Array<
            diesel::sql_types::Nullable<crate::schema::sql_types::SentinelRepo>,
        >, [Option<crate::types::sentinel::SentinelRepo>]>(self.issue_repos)?;
        out.push_sql(", ");
        out.push_bind_param::<diesel::sql_types::Array<
            diesel::sql_types::Nullable<crate::schema::sql_types::PositiveBigint>,
        >, [Option<crate::types::PositiveBigint>]>(self.issue_numbers)?;
        out.push_sql(", ");
        out.push_bind_param::<diesel::sql_types::Array<
            diesel::sql_types::Nullable<crate::schema::sql_types::NonEmptyText>,
        >, [Option<crate::types::NonEmptyText>]>(self.issue_urls)?;
        out.push_sql(
            ") AS u(id, payload_json, issue_repo, issue_number, issue_url)) \
             UPDATE sentinel_actions \
             SET payload_json = u.payload_json, \
             issue_repo = u.issue_repo, \
             issue_number = u.issue_number, \
             issue_url = u.issue_url \
             FROM updates AS u \
             WHERE sentinel_actions.id = u.id \
             AND sentinel_actions.status = 'suggested' \
             RETURNING ",
        );
        self.returning.walk_ast(out)
    }
}

pub async fn refresh_suggestions(
    connection: &mut crate::WriteConnection<'_>,
    updates: &[RefreshSuggestion],
) -> Result<Vec<SentinelAction>, crate::Error> {
    assert!(
        updates.len() <= BATCH_ITEMS_MAX,
        "refresh_suggestions batch size {} exceeds {BATCH_ITEMS_MAX}",
        updates.len()
    );
    if updates.is_empty() {
        return Ok(Vec::new());
    }
    let mut sorted: Vec<&RefreshSuggestion> = updates.iter().collect();
    sorted.sort_by_key(|item| item.id);
    for pair in sorted.windows(2) {
        assert_ne!(pair[0].id, pair[1].id, "refresh_suggestions received duplicate action id");
    }
    let mut refreshed = Vec::with_capacity(sorted.len());
    for chunk in sorted.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let ids: Vec<_> = chunk.iter().map(|item| item.id).collect();
        let payloads: Vec<_> = chunk.iter().map(|item| item.payload_json.clone()).collect();
        let issue_repos: Vec<_> =
            chunk.iter().map(|item| item.issue.as_ref().map(|issue| issue.repo.clone())).collect();
        let issue_numbers: Vec<_> =
            chunk.iter().map(|item| item.issue.as_ref().map(|issue| issue.number)).collect();
        let issue_urls: Vec<_> =
            chunk.iter().map(|item| item.issue.as_ref().map(|issue| issue.url.clone())).collect();
        let rows_max = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let rows: Vec<SentinelAction> = RefreshSuggestions {
            ids: &ids,
            payloads: &payloads,
            issue_repos: &issue_repos,
            issue_numbers: &issue_numbers,
            issue_urls: &issue_urls,
            returning: SentinelAction::as_select(),
        }
        .get_at_most(connection, rows_max)
        .await?;
        refreshed.extend(rows);
    }
    assert!(refreshed.len() <= updates.len());
    Ok(refreshed)
}

pub async fn refresh_suggestion(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SentinelActionId,
    payload: &serde_json::Value,
    issue: Option<&IssueRef>,
) -> Result<Option<SentinelAction>, crate::Error> {
    update_action_in_status!(
        connection,
        id,
        crate::types::sentinel::SentinelActionStatus::Suggested,
        (
            crate::schema::sentinel_actions::payload_json.eq(Some(payload)),
            crate::schema::sentinel_actions::issue_repo.eq(issue.map(|issue| &issue.repo)),
            crate::schema::sentinel_actions::issue_number.eq(issue.map(|issue| issue.number)),
            crate::schema::sentinel_actions::issue_url.eq(issue.map(|issue| &issue.url)),
        ),
    )
}

pub async fn withdraw_suggestion(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SentinelActionId,
    reason: &crate::types::NonEmptyText,
) -> Result<Option<SentinelAction>, crate::Error> {
    let completed_at = database_schema::sql_functions::greatest_timestamptz(
        crate::schema::sentinel_actions::created_at,
        connection.now().get(),
    )
    .nullable();
    update_action_in_status!(
        connection,
        id,
        crate::types::sentinel::SentinelActionStatus::Suggested,
        (
            crate::schema::sentinel_actions::status
                .eq(crate::types::sentinel::SentinelActionStatus::Withdrawn),
            crate::schema::sentinel_actions::reason.eq(Some(reason)),
            crate::schema::sentinel_actions::completed_at.eq(completed_at),
        ),
    )
}

pub async fn withdraw_suggestions(
    connection: &mut crate::WriteConnection<'_>,
    ids: &[crate::types::SentinelActionId],
    reason: &crate::types::NonEmptyText,
) -> Result<Vec<SentinelAction>, crate::Error> {
    assert!(
        ids.len() <= BATCH_ITEMS_MAX,
        "withdraw_suggestions batch size {} exceeds {BATCH_ITEMS_MAX}",
        ids.len()
    );
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let unique = unique_sorted(ids);
    let mut withdrawn = Vec::with_capacity(unique.len());
    for chunk in unique.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let completed_at = database_schema::sql_functions::greatest_timestamptz(
            crate::schema::sentinel_actions::created_at,
            connection.now().get(),
        )
        .nullable();
        let rows_max = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let rows = diesel::update(
            crate::schema::sentinel_actions::table.filter(
                crate::schema::sentinel_actions::id.eq_any(chunk).and(
                    crate::schema::sentinel_actions::status
                        .eq(crate::types::sentinel::SentinelActionStatus::Suggested),
                ),
            ),
        )
        .set((
            crate::schema::sentinel_actions::status
                .eq(crate::types::sentinel::SentinelActionStatus::Withdrawn),
            crate::schema::sentinel_actions::reason.eq(Some(reason)),
            crate::schema::sentinel_actions::completed_at.eq(completed_at),
        ))
        .returning(SentinelAction::as_returning())
        .get_at_most(connection, rows_max)
        .await?;
        withdrawn.extend(rows);
    }
    assert!(withdrawn.len() <= unique.len());
    Ok(withdrawn)
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
pub struct RepoVisibilityRow {
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub visibility: crate::types::ProjectVisibility,
}

pub async fn project_visibilities(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<RepoVisibilityRow>, crate::Error> {
    crate::schema::projects::table
        .order(crate::schema::projects::id.asc())
        .select(RepoVisibilityRow::as_select())
        .load_at_most(connection, PROJECTS_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_control)]
pub struct SentinelControl {
    paused_at: Option<time::OffsetDateTime>,
    pause_reason: Option<crate::types::NonEmptyText>,
    pub swept_at: Option<time::OffsetDateTime>,
    pub slow_swept_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pause<'c> {
    pub at: time::OffsetDateTime,
    pub reason: &'c crate::types::NonEmptyText,
}

impl SentinelControl {
    #[must_use]
    pub fn pause(&self) -> Option<Pause<'_>> {
        match (self.paused_at, &self.pause_reason) {
            (Some(at), Some(reason)) => Some(Pause { at, reason }),
            (None, None) => None,
            (Some(_), None) | (None, Some(_)) => {
                unreachable!("sentinel_control_paused_with_reason holds both or neither")
            },
        }
    }

    #[must_use]
    pub fn paused(&self) -> bool {
        self.pause().is_some()
    }
}

pub async fn control(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<SentinelControl, crate::Error> {
    crate::schema::sentinel_control::table
        .select(SentinelControl::as_select())
        .load_one(connection)
        .await
}

pub async fn lock_control(
    connection: &mut crate::WriteConnection<'_>,
) -> Result<SentinelControl, crate::Error> {
    crate::schema::sentinel_control::table
        .for_update()
        .select(SentinelControl::as_select())
        .load_one(connection)
        .await
}

pub async fn set_pause(
    connection: &mut crate::WriteConnection<'_>,
    reason: Option<&crate::types::NonEmptyText>,
) -> Result<SentinelControl, crate::Error> {
    let paused_at = reason.map(|_| connection.now().get());
    diesel::update(crate::schema::sentinel_control::table)
        .set((
            crate::schema::sentinel_control::paused_at.eq(paused_at),
            crate::schema::sentinel_control::pause_reason.eq(reason),
        ))
        .returning(SentinelControl::as_returning())
        .get_one(connection)
        .await
}

pub async fn record_sweep(
    connection: &mut crate::WriteConnection<'_>,
    swept_at: time::OffsetDateTime,
    slow_swept_at: Option<time::OffsetDateTime>,
) -> Result<SentinelControl, crate::Error> {
    diesel::update(crate::schema::sentinel_control::table)
        .set((
            crate::schema::sentinel_control::swept_at.eq(Some(swept_at)),
            crate::schema::sentinel_control::slow_swept_at.eq(slow_swept_at),
        ))
        .returning(SentinelControl::as_returning())
        .get_one(connection)
        .await
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_findings)]
pub struct FindingStateCount {
    pub state: crate::types::sentinel::SentinelFindingState,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    pub count: i64,
}

pub async fn count_findings_by_state(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<FindingStateCount>, crate::Error> {
    let limit = std::num::NonZeroU16::new(FINDING_STATES)
        .unwrap_or_else(|| unreachable!("FINDING_STATES is positive"));
    crate::schema::sentinel_findings::table
        .group_by(crate::schema::sentinel_findings::state)
        .select(FindingStateCount::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn snooze_finding(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    until: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    diesel::update(crate::schema::sentinel_findings::table.find(fingerprint))
        .set((
            crate::schema::sentinel_findings::snoozed_until.eq(Some(until)),
            crate::schema::sentinel_findings::updated_at.eq(connection.now().get()),
        ))
        .returning(SentinelFinding::as_returning())
        .get_at_most_one(connection)
        .await
}

pub async fn filing_action(
    connection: &mut crate::ReadConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    requested: Option<crate::types::SentinelActionId>,
) -> Result<Option<SentinelAction>, crate::Error> {
    let kinds = [
        crate::types::sentinel::SentinelActionKind::FileIssue,
        crate::types::sentinel::SentinelActionKind::Open,
        crate::types::sentinel::SentinelActionKind::Comment,
        crate::types::sentinel::SentinelActionKind::Reopen,
        crate::types::sentinel::SentinelActionKind::Quiet,
    ];
    let filed = [
        crate::types::sentinel::SentinelActionStatus::Enqueued,
        crate::types::sentinel::SentinelActionStatus::Succeeded,
        crate::types::sentinel::SentinelActionStatus::Failed,
    ];
    if let Some(pending) = find_pending_action(connection, fingerprint).await?
        && kinds.contains(&pending.kind)
    {
        return Ok(Some(pending));
    }
    let mut query = crate::schema::sentinel_actions::table
        .filter(crate::schema::sentinel_actions::fingerprint.eq(fingerprint))
        .filter(crate::schema::sentinel_actions::kind.eq_any(kinds))
        .filter(crate::schema::sentinel_actions::status.eq_any(filed))
        .into_boxed();
    if let Some(id) = requested {
        query = query.filter(crate::schema::sentinel_actions::id.eq(id));
    }
    let mut rows = query
        .order((
            crate::schema::sentinel_actions::created_at.desc(),
            crate::schema::sentinel_actions::id.desc(),
        ))
        .select(SentinelAction::as_select())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    Ok(rows.pop())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubIssueSync {
    pub existing: SentinelFinding,
    pub sync: SyncGithubIssue,
}

struct PlannedGithubIssueSync {
    fingerprint: crate::types::sentinel::SentinelFingerprint,
    state: crate::types::sentinel::SentinelFindingState,
    issue_repo: crate::types::sentinel::SentinelRepo,
    issue_number: crate::types::PositiveBigint,
    issue_url: crate::types::NonEmptyText,
    issue_created_at: time::OffsetDateTime,
    issue_updated_at: time::OffsetDateTime,
    hold_reason: Option<crate::types::NonEmptyText>,
    quiet_notified_at: Option<time::OffsetDateTime>,
}

fn plan_github_issue_sync(
    existing: &SentinelFinding,
    sync: &SyncGithubIssue,
) -> Option<PlannedGithubIssueSync> {
    if existing.state == crate::types::sentinel::SentinelFindingState::Muted {
        assert!(existing.mute_reason.is_some());
    }
    if existing.state == crate::types::sentinel::SentinelFindingState::Quiet {
        assert!(existing.quiet_notified_at.is_some());
    }
    let next_state = if existing.state == crate::types::sentinel::SentinelFindingState::Muted {
        crate::types::sentinel::SentinelFindingState::Muted
    } else {
        match sync.state {
            GithubIssueState::ClosedNotPlanned => {
                crate::types::sentinel::SentinelFindingState::ClosedNotPlanned
            },
            GithubIssueState::ClosedCompleted => {
                crate::types::sentinel::SentinelFindingState::ClosedCompleted
            },
            GithubIssueState::Open => {
                if existing.state == crate::types::sentinel::SentinelFindingState::Quiet {
                    crate::types::sentinel::SentinelFindingState::Quiet
                } else {
                    crate::types::sentinel::SentinelFindingState::Open
                }
            },
        }
    };
    let next_hold_reason =
        if next_state == crate::types::sentinel::SentinelFindingState::ClosedCompleted {
            existing.hold_reason.clone()
        } else {
            None
        };
    let next_quiet_notified_at = match next_state {
        crate::types::sentinel::SentinelFindingState::Held
        | crate::types::sentinel::SentinelFindingState::Open => None,
        crate::types::sentinel::SentinelFindingState::Quiet
        | crate::types::sentinel::SentinelFindingState::ClosedCompleted
        | crate::types::sentinel::SentinelFindingState::ClosedNotPlanned
        | crate::types::sentinel::SentinelFindingState::Muted => existing.quiet_notified_at,
    };
    assert_ne!(next_state, crate::types::sentinel::SentinelFindingState::Held);
    if next_state == crate::types::sentinel::SentinelFindingState::Quiet {
        assert!(next_quiet_notified_at.is_some());
    }
    if next_state == crate::types::sentinel::SentinelFindingState::Open {
        assert!(next_hold_reason.is_none());
        assert!(next_quiet_notified_at.is_none());
    }
    let unchanged = existing.state == next_state
        && existing.issue_repo.as_ref() == Some(&sync.issue.reference.repo)
        && existing.issue_number == Some(sync.issue.reference.number)
        && existing.issue_url.as_ref() == Some(&sync.issue.reference.url)
        && existing.issue_created_at == Some(sync.issue.created_at)
        && existing.issue_updated_at == Some(sync.issue.updated_at)
        && existing.hold_reason == next_hold_reason
        && existing.quiet_notified_at == next_quiet_notified_at;
    if unchanged {
        return None;
    }
    Some(PlannedGithubIssueSync {
        fingerprint: existing.fingerprint.clone(),
        state: next_state,
        issue_repo: sync.issue.reference.repo.clone(),
        issue_number: sync.issue.reference.number,
        issue_url: sync.issue.reference.url.clone(),
        issue_created_at: sync.issue.created_at,
        issue_updated_at: sync.issue.updated_at,
        hold_reason: next_hold_reason,
        quiet_notified_at: next_quiet_notified_at,
    })
}

struct SyncGithubIssues<'a> {
    fingerprints: &'a [crate::types::sentinel::SentinelFingerprint],
    states: &'a [crate::types::sentinel::SentinelFindingState],
    issue_repos: &'a [crate::types::sentinel::SentinelRepo],
    issue_numbers: &'a [crate::types::PositiveBigint],
    issue_urls: &'a [crate::types::NonEmptyText],
    issue_created_ats: &'a [time::OffsetDateTime],
    issue_updated_ats: &'a [time::OffsetDateTime],
    hold_reasons: &'a [Option<crate::types::NonEmptyText>],
    quiet_notified_ats: &'a [Option<time::OffsetDateTime>],
    now: time::OffsetDateTime,
    returning: diesel::dsl::AsSelect<SentinelFinding, diesel::pg::Pg>,
}

impl database_runtime::WritableCte for SyncGithubIssues<'_> {
    const WRITE: database_runtime::CteWrite = database_runtime::CteWrite::Update;
}

impl diesel::query_builder::QueryId for SyncGithubIssues<'_> {
    type QueryId = SyncGithubIssues<'static>;

    const HAS_STATIC_QUERY_ID: bool = true;
}

impl diesel::query_builder::Query for SyncGithubIssues<'_> {
    type SqlType = diesel::dsl::AsSelect<SentinelFinding, diesel::pg::Pg>;
}

impl diesel::query_builder::QueryFragment<diesel::pg::Pg> for SyncGithubIssues<'_> {
    fn walk_ast<'b>(
        &'b self,
        mut out: diesel::query_builder::AstPass<'_, 'b, diesel::pg::Pg>,
    ) -> diesel::QueryResult<()> {
        let len = self.fingerprints.len();
        assert_ne!(len, 0);
        assert_eq!(self.states.len(), len);
        assert_eq!(self.issue_repos.len(), len);
        assert_eq!(self.issue_numbers.len(), len);
        assert_eq!(self.issue_urls.len(), len);
        assert_eq!(self.issue_created_ats.len(), len);
        assert_eq!(self.issue_updated_ats.len(), len);
        assert_eq!(self.hold_reasons.len(), len);
        assert_eq!(self.quiet_notified_ats.len(), len);
        out.push_sql(
            "WITH updates AS (\
             SELECT fingerprint, state, issue_repo, issue_number, issue_url, \
             issue_created_at, issue_updated_at, hold_reason, quiet_notified_at FROM unnest(",
        );
        out.push_bind_param::<
            diesel::sql_types::Array<crate::schema::sql_types::SentinelFingerprint>,
            [crate::types::sentinel::SentinelFingerprint],
        >(self.fingerprints)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<crate::schema::sql_types::SentinelFindingState>,
            [crate::types::sentinel::SentinelFindingState],
        >(self.states)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<crate::schema::sql_types::SentinelRepo>,
            [crate::types::sentinel::SentinelRepo],
        >(self.issue_repos)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<crate::schema::sql_types::PositiveBigint>,
            [crate::types::PositiveBigint],
        >(self.issue_numbers)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<crate::schema::sql_types::NonEmptyText>,
            [crate::types::NonEmptyText],
        >(self.issue_urls)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::Timestamptz>,
            [time::OffsetDateTime],
        >(self.issue_created_ats)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::Timestamptz>,
            [time::OffsetDateTime],
        >(self.issue_updated_ats)?;
        out.push_sql(", ");
        out.push_bind_param::<diesel::sql_types::Array<
            diesel::sql_types::Nullable<crate::schema::sql_types::NonEmptyText>,
        >, [Option<crate::types::NonEmptyText>]>(self.hold_reasons)?;
        out.push_sql(", ");
        out.push_bind_param::<
            diesel::sql_types::Array<diesel::sql_types::Nullable<diesel::sql_types::Timestamptz>>,
            [Option<time::OffsetDateTime>],
        >(self.quiet_notified_ats)?;
        out.push_sql(
            ") AS u(fingerprint, state, issue_repo, issue_number, issue_url, \
             issue_created_at, issue_updated_at, hold_reason, quiet_notified_at)) \
             UPDATE sentinel_findings \
             SET state = u.state, \
             issue_repo = u.issue_repo, \
             issue_number = u.issue_number, \
             issue_url = u.issue_url, \
             issue_created_at = u.issue_created_at, \
             issue_updated_at = u.issue_updated_at, \
             hold_reason = u.hold_reason, \
             quiet_notified_at = u.quiet_notified_at, \
             updated_at = ",
        );
        out.push_bind_param::<diesel::sql_types::Timestamptz, time::OffsetDateTime>(&self.now)?;
        out.push_sql(
            " FROM updates AS u \
             WHERE sentinel_findings.fingerprint = u.fingerprint \
             RETURNING ",
        );
        self.returning.walk_ast(out)
    }
}

pub async fn sync_github_issues(
    connection: &mut crate::WriteConnection<'_>,
    updates: &[GithubIssueSync],
    now: time::OffsetDateTime,
) -> Result<Vec<SentinelFinding>, crate::Error> {
    assert!(
        updates.len() <= BATCH_ITEMS_MAX,
        "sync_github_issues batch size {} exceeds {BATCH_ITEMS_MAX}",
        updates.len()
    );
    if updates.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut planned = Vec::with_capacity(updates.len());
    for item in updates {
        assert!(
            seen.insert(&item.existing.fingerprint),
            "sync_github_issues received duplicate fingerprint"
        );
        if let Some(change) = plan_github_issue_sync(&item.existing, &item.sync) {
            planned.push(change);
        }
    }
    if planned.is_empty() {
        return Ok(Vec::new());
    }
    planned.sort_by(|left, right| left.fingerprint.cmp(&right.fingerprint));
    let mut synced = Vec::with_capacity(planned.len());
    for chunk in planned.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let fingerprints: Vec<_> = chunk.iter().map(|item| item.fingerprint.clone()).collect();
        let states: Vec<_> = chunk.iter().map(|item| item.state).collect();
        let issue_repos: Vec<_> = chunk.iter().map(|item| item.issue_repo.clone()).collect();
        let issue_numbers: Vec<_> = chunk.iter().map(|item| item.issue_number).collect();
        let issue_urls: Vec<_> = chunk.iter().map(|item| item.issue_url.clone()).collect();
        let issue_created_ats: Vec<_> = chunk.iter().map(|item| item.issue_created_at).collect();
        let issue_updated_ats: Vec<_> = chunk.iter().map(|item| item.issue_updated_at).collect();
        let hold_reasons: Vec<_> = chunk.iter().map(|item| item.hold_reason.clone()).collect();
        let quiet_notified_ats: Vec<_> = chunk.iter().map(|item| item.quiet_notified_at).collect();
        let expected = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let rows: Vec<SentinelFinding> = SyncGithubIssues {
            fingerprints: &fingerprints,
            states: &states,
            issue_repos: &issue_repos,
            issue_numbers: &issue_numbers,
            issue_urls: &issue_urls,
            issue_created_ats: &issue_created_ats,
            issue_updated_ats: &issue_updated_ats,
            hold_reasons: &hold_reasons,
            quiet_notified_ats: &quiet_notified_ats,
            now,
            returning: SentinelFinding::as_select(),
        }
        .get_exact(connection, expected)
        .await?;
        synced.extend(rows);
    }
    assert_eq!(synced.len(), planned.len());
    Ok(synced)
}

#[cfg(feature = "testing")]
pub async fn sync_github_issue(
    connection: &mut crate::WriteConnection<'_>,
    existing: SentinelFinding,
    sync: &SyncGithubIssue,
    now: time::OffsetDateTime,
) -> Result<SentinelFinding, crate::Error> {
    let Some(change) = plan_github_issue_sync(&existing, sync) else {
        return Ok(existing);
    };
    diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq(&change.fingerprint)),
    )
    .set((
        crate::schema::sentinel_findings::state.eq(change.state),
        crate::schema::sentinel_findings::issue_repo.eq(Some(&change.issue_repo)),
        crate::schema::sentinel_findings::issue_number.eq(Some(change.issue_number)),
        crate::schema::sentinel_findings::issue_url.eq(Some(&change.issue_url)),
        crate::schema::sentinel_findings::issue_created_at.eq(Some(change.issue_created_at)),
        crate::schema::sentinel_findings::issue_updated_at.eq(Some(change.issue_updated_at)),
        crate::schema::sentinel_findings::hold_reason.eq(change.hold_reason),
        crate::schema::sentinel_findings::quiet_notified_at.eq(change.quiet_notified_at),
        crate::schema::sentinel_findings::updated_at.eq(now),
    ))
    .returning(SentinelFinding::as_returning())
    .get_one(connection)
    .await
}

pub async fn upsert_observed_findings(
    connection: &mut crate::WriteConnection<'_>,
    observed: &[UpsertObservedFinding],
) -> Result<Vec<SentinelFinding>, crate::Error> {
    assert!(
        observed.len() <= BATCH_ITEMS_MAX,
        "upsert_observed_findings batch size {} exceeds {BATCH_ITEMS_MAX}",
        observed.len()
    );
    if observed.is_empty() {
        return Ok(Vec::new());
    }
    let mut sorted: Vec<&UpsertObservedFinding> = observed.iter().collect();
    sorted.sort_by(|left, right| left.fingerprint.cmp(&right.fingerprint));
    for pair in sorted.windows(2) {
        assert_ne!(
            pair[0].fingerprint, pair[1].fingerprint,
            "upsert_observed_findings received duplicate fingerprint"
        );
    }
    let zero = crate::types::NonNegativeInteger::try_from(0)
        .unwrap_or_else(|_| unreachable!("0 is non-negative"));
    let updated_at = connection.now().get();
    let no_quiet_notified_at: Option<time::OffsetDateTime> = None;
    let monotonic_last_seen = database_schema::sql_functions::greatest_timestamptz(
        crate::schema::sentinel_findings::last_seen,
        diesel::upsert::excluded(crate::schema::sentinel_findings::last_seen),
    );
    let mut upserted = Vec::with_capacity(sorted.len());
    for chunk in sorted.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let values: Vec<_> = chunk
            .iter()
            .map(|row| {
                let issue_repo = row.issue.as_ref().map(|link| &link.reference.repo);
                let issue_number = row.issue.as_ref().map(|link| link.reference.number);
                let issue_url = row.issue.as_ref().map(|link| &link.reference.url);
                let issue_created_at = row.issue.as_ref().map(|link| link.created_at);
                let issue_updated_at = row.issue.as_ref().map(|link| link.updated_at);
                (
                    crate::schema::sentinel_findings::fingerprint.eq(&row.fingerprint),
                    crate::schema::sentinel_findings::first_seen.eq(row.seen_at),
                    crate::schema::sentinel_findings::last_seen.eq(row.seen_at),
                    crate::schema::sentinel_findings::probe.eq(&row.probe),
                    crate::schema::sentinel_findings::kind.eq(row.kind),
                    crate::schema::sentinel_findings::subject.eq(&row.subject),
                    crate::schema::sentinel_findings::severity.eq(row.severity),
                    crate::schema::sentinel_findings::title.eq(&row.title),
                    crate::schema::sentinel_findings::state.eq(row.state),
                    crate::schema::sentinel_findings::issue_repo.eq(issue_repo),
                    crate::schema::sentinel_findings::issue_number.eq(issue_number),
                    crate::schema::sentinel_findings::issue_url.eq(issue_url),
                    crate::schema::sentinel_findings::issue_created_at.eq(issue_created_at),
                    crate::schema::sentinel_findings::issue_updated_at.eq(issue_updated_at),
                    crate::schema::sentinel_findings::hold_reason.eq(row.hold_reason.as_ref()),
                    crate::schema::sentinel_findings::mute_reason.eq(row.mute_reason.as_ref()),
                    crate::schema::sentinel_findings::runbook.eq(row.runbook.as_ref()),
                    crate::schema::sentinel_findings::evidence_json.eq(&row.evidence_json),
                    crate::schema::sentinel_findings::absent_sweeps.eq(zero),
                    crate::schema::sentinel_findings::quiet_notified_at.eq(no_quiet_notified_at),
                    crate::schema::sentinel_findings::updated_at.eq(updated_at),
                )
            })
            .collect();
        let expected = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let rows = diesel::insert_into(crate::schema::sentinel_findings::table)
            .values(values)
            .on_conflict(crate::schema::sentinel_findings::fingerprint)
            .do_update()
            .set((
                crate::schema::sentinel_findings::last_seen.eq(monotonic_last_seen),
                crate::schema::sentinel_findings::probe
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::probe)),
                crate::schema::sentinel_findings::kind
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::kind)),
                crate::schema::sentinel_findings::subject
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::subject)),
                crate::schema::sentinel_findings::severity
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::severity)),
                crate::schema::sentinel_findings::title
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::title)),
                crate::schema::sentinel_findings::state
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::state)),
                crate::schema::sentinel_findings::issue_repo
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::issue_repo)),
                crate::schema::sentinel_findings::issue_number
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::issue_number)),
                crate::schema::sentinel_findings::issue_url
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::issue_url)),
                crate::schema::sentinel_findings::issue_created_at.eq(diesel::upsert::excluded(
                    crate::schema::sentinel_findings::issue_created_at,
                )),
                crate::schema::sentinel_findings::issue_updated_at.eq(diesel::upsert::excluded(
                    crate::schema::sentinel_findings::issue_updated_at,
                )),
                crate::schema::sentinel_findings::hold_reason
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::hold_reason)),
                crate::schema::sentinel_findings::mute_reason
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::mute_reason)),
                crate::schema::sentinel_findings::runbook
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::runbook)),
                crate::schema::sentinel_findings::evidence_json
                    .eq(diesel::upsert::excluded(crate::schema::sentinel_findings::evidence_json)),
                crate::schema::sentinel_findings::absent_sweeps.eq(zero),
                crate::schema::sentinel_findings::quiet_notified_at.eq(no_quiet_notified_at),
                crate::schema::sentinel_findings::updated_at.eq(updated_at),
            ))
            .returning(SentinelFinding::as_returning())
            .get_exact(connection, expected)
            .await?;
        upserted.extend(rows);
    }
    assert_eq!(upserted.len(), observed.len());
    Ok(upserted)
}

pub async fn upsert_observed_finding(
    connection: &mut crate::WriteConnection<'_>,
    observed: &UpsertObservedFinding,
) -> Result<SentinelFinding, crate::Error> {
    let mut rows = upsert_observed_findings(connection, std::slice::from_ref(observed)).await?;
    assert_eq!(rows.len(), 1);
    Ok(rows.pop().unwrap_or_else(|| unreachable!("upserting one finding returns one row")))
}

pub async fn update_alert_observation(
    connection: &mut crate::WriteConnection<'_>,
    row: &SentinelFinding,
    evidence: &serde_json::Value,
    last_seen: time::OffsetDateTime,
) -> Result<SentinelFinding, crate::Error> {
    diesel::update(crate::schema::sentinel_findings::table.find(&row.fingerprint))
        .set((
            crate::schema::sentinel_findings::evidence_json.eq(evidence),
            crate::schema::sentinel_findings::last_seen.eq(last_seen.max(row.last_seen)),
            crate::schema::sentinel_findings::updated_at.eq(connection.now().get()),
        ))
        .returning(SentinelFinding::as_returning())
        .get_one(connection)
        .await
}

pub async fn mark_alert_absent(
    connection: &mut crate::WriteConnection<'_>,
    row: SentinelFinding,
) -> Result<SentinelFinding, crate::Error> {
    if *row.absent_sweeps > 0 {
        return Ok(row);
    }
    let one = crate::types::NonNegativeInteger::try_from(1)
        .unwrap_or_else(|_| unreachable!("1 is non-negative"));
    diesel::update(crate::schema::sentinel_findings::table.find(&row.fingerprint))
        .set((
            crate::schema::sentinel_findings::absent_sweeps.eq(one),
            crate::schema::sentinel_findings::updated_at.eq(connection.now().get()),
        ))
        .returning(SentinelFinding::as_returning())
        .get_one(connection)
        .await
}

pub async fn upsert_resolved_finding(
    connection: &mut crate::WriteConnection<'_>,
    observed: &UpsertObservedFinding,
    previous: Option<&SentinelFinding>,
) -> Result<SentinelFinding, crate::Error> {
    let one = crate::types::NonNegativeInteger::try_from(1)
        .unwrap_or_else(|_| unreachable!("1 is non-negative"));
    let absent = previous.map_or(one, |row| row.absent_sweeps.max(one));
    let quiet_notified_at = previous.and_then(|row| row.quiet_notified_at);
    upsert_finding(connection, observed, absent, quiet_notified_at).await
}

async fn upsert_finding(
    connection: &mut crate::WriteConnection<'_>,
    observed: &UpsertObservedFinding,
    absent: crate::types::NonNegativeInteger,
    quiet_notified_at: Option<time::OffsetDateTime>,
) -> Result<SentinelFinding, crate::Error> {
    let updated_at = connection.now().get();
    let issue_repo = observed.issue.as_ref().map(|link| &link.reference.repo);
    let issue_number = observed.issue.as_ref().map(|link| link.reference.number);
    let issue_url = observed.issue.as_ref().map(|link| &link.reference.url);
    let issue_created_at = observed.issue.as_ref().map(|link| link.created_at);
    let issue_updated_at = observed.issue.as_ref().map(|link| link.updated_at);
    let monotonic_last_seen = database_schema::sql_functions::greatest_timestamptz(
        crate::schema::sentinel_findings::last_seen,
        observed.seen_at,
    );
    let written_either_way = || {
        (
            crate::schema::sentinel_findings::probe.eq(&observed.probe),
            crate::schema::sentinel_findings::kind.eq(observed.kind),
            crate::schema::sentinel_findings::subject.eq(&observed.subject),
            crate::schema::sentinel_findings::severity.eq(observed.severity),
            crate::schema::sentinel_findings::title.eq(&observed.title),
            crate::schema::sentinel_findings::state.eq(observed.state),
            crate::schema::sentinel_findings::issue_repo.eq(issue_repo),
            crate::schema::sentinel_findings::issue_number.eq(issue_number),
            crate::schema::sentinel_findings::issue_url.eq(issue_url),
            crate::schema::sentinel_findings::issue_created_at.eq(issue_created_at),
            crate::schema::sentinel_findings::issue_updated_at.eq(issue_updated_at),
            crate::schema::sentinel_findings::hold_reason.eq(observed.hold_reason.as_ref()),
            crate::schema::sentinel_findings::mute_reason.eq(observed.mute_reason.as_ref()),
            crate::schema::sentinel_findings::runbook.eq(observed.runbook.as_ref()),
            crate::schema::sentinel_findings::evidence_json.eq(&observed.evidence_json),
            crate::schema::sentinel_findings::absent_sweeps.eq(absent),
            crate::schema::sentinel_findings::quiet_notified_at.eq(quiet_notified_at),
            crate::schema::sentinel_findings::updated_at.eq(updated_at),
        )
    };
    diesel::insert_into(crate::schema::sentinel_findings::table)
        .values((
            crate::schema::sentinel_findings::fingerprint.eq(&observed.fingerprint),
            crate::schema::sentinel_findings::first_seen.eq(observed.seen_at),
            crate::schema::sentinel_findings::last_seen.eq(observed.seen_at),
            written_either_way(),
        ))
        .on_conflict(crate::schema::sentinel_findings::fingerprint)
        .do_update()
        .set((
            crate::schema::sentinel_findings::last_seen.eq(monotonic_last_seen),
            written_either_way(),
        ))
        .returning(SentinelFinding::as_returning())
        .get_one(connection)
        .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StopsAt {
    pub sweeps_missed: std::num::NonZeroU16,
    pub last_seen: time::OffsetDateTime,
}

pub async fn increment_absent_sweeps(
    connection: &mut crate::WriteConnection<'_>,
    seen_fingerprints: &[crate::types::sentinel::SentinelFingerprint],
    failed_probes: &[crate::types::sentinel::SentinelProbeName],
    started_at: time::OffsetDateTime,
    stops_at: StopsAt,
) -> Result<usize, crate::Error> {
    let limit = std::num::NonZeroU16::new(TRACKED_FINDINGS_MAX)
        .unwrap_or_else(|| unreachable!("TRACKED_FINDINGS_MAX is positive"));
    let counted: Vec<_> = crate::types::sentinel::SentinelFindingState::ALL
        .iter()
        .copied()
        .filter(|state| state.counts_missed_sweeps())
        .collect();
    let max_sweeps = crate::types::NonNegativeInteger::try_from(i32::MAX)
        .unwrap_or_else(|_| unreachable!("i32::MAX is non-negative"));
    let rows: Vec<FingerprintRow> = crate::schema::sentinel_findings::table
        .filter(
            crate::schema::sentinel_findings::state
                .eq_any(counted)
                .and(crate::schema::sentinel_findings::stopped.eq(false))
                .and(crate::schema::sentinel_findings::last_seen.le(started_at))
                .and(crate::schema::sentinel_findings::absent_sweeps.lt(max_sweeps))
                .and(crate::schema::sentinel_findings::fingerprint.ne_all(seen_fingerprints))
                .and(crate::schema::sentinel_findings::probe.ne_all(failed_probes)),
        )
        .order(crate::schema::sentinel_findings::fingerprint.asc())
        .for_update()
        .select(FingerprintRow::as_select())
        .load_up_to(connection, limit)
        .await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let fingerprints: Vec<crate::types::sentinel::SentinelFingerprint> =
        rows.into_iter().map(|row| row.fingerprint).collect();
    let one = crate::types::NonNegativeInteger::try_from(1)
        .unwrap_or_else(|_| unreachable!("1 is non-negative"));
    let incremented = PlusNonNegativeInteger::new(
        crate::schema::sentinel_findings::absent_sweeps,
        one.into_sql::<crate::schema::sql_types::NonNegativeInteger>(),
    );
    let missed_before =
        crate::types::NonNegativeInteger::try_from(i32::from(stops_at.sweeps_missed.get()) - 1)
            .unwrap_or_else(|_| unreachable!("one less than a positive number is non-negative"));
    let stops = crate::schema::sentinel_findings::absent_sweeps
        .ge(missed_before)
        .and(crate::schema::sentinel_findings::last_seen.le(stops_at.last_seen));
    let updated = diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq_any(&fingerprints)),
    )
    .set((
        crate::schema::sentinel_findings::absent_sweeps.eq(incremented),
        crate::schema::sentinel_findings::stopped.eq(stops),
        crate::schema::sentinel_findings::updated_at.eq(connection.now().get()),
    ))
    .execute_at_most(connection, usize::from(TRACKED_FINDINGS_MAX))
    .await?;
    assert_eq!(updated, fingerprints.len());
    Ok(updated)
}

pub async fn stop_finding(
    connection: &mut crate::WriteConnection<'_>,
    row: SentinelFinding,
    evidence_json: &serde_json::Value,
) -> Result<SentinelFinding, crate::Error> {
    if row.stopped {
        return Ok(row);
    }
    let one = crate::types::NonNegativeInteger::try_from(1)
        .unwrap_or_else(|_| unreachable!("1 is non-negative"));
    diesel::update(crate::schema::sentinel_findings::table.find(&row.fingerprint))
        .set((
            crate::schema::sentinel_findings::evidence_json.eq(evidence_json),
            crate::schema::sentinel_findings::absent_sweeps.eq(row.absent_sweeps.max(one)),
            crate::schema::sentinel_findings::stopped.eq(true),
            crate::schema::sentinel_findings::updated_at.eq(connection.now().get()),
        ))
        .returning(SentinelFinding::as_returning())
        .get_one(connection)
        .await
}

struct PruneSightings<'a> {
    fingerprints: &'a [crate::types::sentinel::SentinelFingerprint],
    keep: i64,
    keep_max: i64,
}

impl database_runtime::WritableCte for PruneSightings<'_> {
    const WRITE: database_runtime::CteWrite = database_runtime::CteWrite::Delete;
}

impl diesel::query_builder::QueryId for PruneSightings<'_> {
    type QueryId = PruneSightings<'static>;

    const HAS_STATIC_QUERY_ID: bool = true;
}

impl diesel::query_builder::QueryFragment<diesel::pg::Pg> for PruneSightings<'_> {
    fn walk_ast<'b>(
        &'b self,
        mut out: diesel::query_builder::AstPass<'_, 'b, diesel::pg::Pg>,
    ) -> diesel::QueryResult<()> {
        assert_ne!(self.fingerprints.len(), 0);
        assert!(self.keep > 0);
        assert!(self.keep_max > self.keep);
        out.push_sql(
            "WITH excess AS (\
             SELECT id FROM (\
             SELECT id, row_number() OVER (\
             PARTITION BY fingerprint ORDER BY seen_at DESC, id DESC\
             ) AS rn \
             FROM sentinel_sightings \
             WHERE fingerprint = ANY(",
        );
        out.push_bind_param::<
            diesel::sql_types::Array<crate::schema::sql_types::SentinelFingerprint>,
            [crate::types::sentinel::SentinelFingerprint],
        >(self.fingerprints)?;
        out.push_sql(")) AS ranked WHERE rn > ");
        out.push_bind_param::<diesel::sql_types::BigInt, i64>(&self.keep)?;
        out.push_sql(" AND rn <= ");
        out.push_bind_param::<diesel::sql_types::BigInt, i64>(&self.keep_max)?;
        out.push_sql(
            ") DELETE FROM sentinel_sightings \
             WHERE id = ANY(ARRAY(SELECT id FROM excess))",
        );
        Ok(())
    }
}

pub async fn insert_sightings_bounded(
    connection: &mut crate::WriteConnection<'_>,
    sightings: &[NewSentinelSighting],
) -> Result<Vec<crate::types::SentinelSightingId>, crate::Error> {
    assert!(
        sightings.len() <= BATCH_ITEMS_MAX,
        "insert_sightings_bounded batch size {} exceeds {BATCH_ITEMS_MAX}",
        sightings.len()
    );
    if sightings.is_empty() {
        return Ok(Vec::new());
    }
    let keep = i64::from(SIGHTINGS_PER_FINDING_MAX);
    let keep_max = keep + i64::from(SIGHTINGS_PRUNE_BATCH_MAX);
    let mut inserted_ids = Vec::with_capacity(sightings.len());
    for chunk in sightings.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let values: Vec<_> = chunk
            .iter()
            .map(|row| {
                (
                    crate::schema::sentinel_sightings::fingerprint.eq(&row.fingerprint),
                    crate::schema::sentinel_sightings::seen_at.eq(row.seen_at),
                    crate::schema::sentinel_sightings::severity.eq(row.severity),
                    crate::schema::sentinel_sightings::title.eq(&row.title),
                    crate::schema::sentinel_sightings::evidence_json.eq(&row.evidence_json),
                )
            })
            .collect();
        let expected = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let ids: Vec<crate::types::SentinelSightingId> =
            diesel::insert_into(crate::schema::sentinel_sightings::table)
                .values(values)
                .returning(crate::schema::sentinel_sightings::id)
                .get_exact(connection, expected)
                .await?;
        inserted_ids.extend(ids);
        let chunk_fingerprints: Vec<_> = chunk.iter().map(|row| row.fingerprint.clone()).collect();
        let fingerprints = unique_sorted(&chunk_fingerprints);
        let prune_max = usize::from(SIGHTINGS_PRUNE_BATCH_MAX) * fingerprints.len();
        let deleted = PruneSightings { fingerprints: &fingerprints, keep, keep_max }
            .execute_at_most(connection, prune_max)
            .await?;
        assert!(deleted <= prune_max);
    }
    assert_eq!(inserted_ids.len(), sightings.len());
    Ok(inserted_ids)
}

pub async fn insert_action(
    connection: &mut crate::WriteConnection<'_>,
    action: &NewSentinelAction,
) -> Result<SentinelAction, crate::Error> {
    let mut rows = insert_actions(connection, std::slice::from_ref(action)).await?;
    assert_eq!(rows.len(), 1);
    Ok(rows.pop().unwrap_or_else(|| unreachable!("inserting one action returns one row")))
}

pub async fn insert_actions(
    connection: &mut crate::WriteConnection<'_>,
    actions: &[NewSentinelAction],
) -> Result<Vec<SentinelAction>, crate::Error> {
    assert!(
        actions.len() <= BATCH_ITEMS_MAX,
        "insert_actions batch size {} exceeds {BATCH_ITEMS_MAX}",
        actions.len()
    );
    if actions.is_empty() {
        return Ok(Vec::new());
    }
    let no_error: Option<&crate::types::NonEmptyText> = None;
    let mut inserted = Vec::with_capacity(actions.len());
    for chunk in actions.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let values: Vec<_> = chunk
            .iter()
            .map(|action| {
                let issue_repo = action.issue.as_ref().map(|issue| &issue.repo);
                let issue_number = action.issue.as_ref().map(|issue| issue.number);
                let issue_url = action.issue.as_ref().map(|issue| &issue.url);
                (
                    crate::schema::sentinel_actions::fingerprint.eq(&action.fingerprint),
                    crate::schema::sentinel_actions::kind.eq(action.kind),
                    crate::schema::sentinel_actions::status.eq(action.status),
                    crate::schema::sentinel_actions::reason.eq(action.reason.as_ref()),
                    crate::schema::sentinel_actions::issue_repo.eq(issue_repo),
                    crate::schema::sentinel_actions::issue_number.eq(issue_number),
                    crate::schema::sentinel_actions::issue_url.eq(issue_url),
                    crate::schema::sentinel_actions::payload_json.eq(action.payload_json.as_ref()),
                    crate::schema::sentinel_actions::grade.eq(action.grade),
                    crate::schema::sentinel_actions::explained_at
                        .eq(action.explained.then_some(action.created_at)),
                    crate::schema::sentinel_actions::error_message.eq(no_error),
                    crate::schema::sentinel_actions::created_at.eq(action.created_at),
                    crate::schema::sentinel_actions::completed_at.eq(action.completed_at),
                )
            })
            .collect();
        let expected = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let rows = diesel::insert_into(crate::schema::sentinel_actions::table)
            .values(values)
            .returning(SentinelAction::as_returning())
            .get_exact(connection, expected)
            .await?;
        inserted.extend(rows);
    }
    assert_eq!(inserted.len(), actions.len());
    Ok(inserted)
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

pub async fn find_pending_action(
    connection: &mut crate::ReadConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
) -> Result<Option<SentinelAction>, crate::Error> {
    crate::schema::sentinel_actions::table
        .filter(
            crate::schema::sentinel_actions::fingerprint.eq(fingerprint).and(
                crate::schema::sentinel_actions::status
                    .eq(crate::types::sentinel::SentinelActionStatus::Enqueued),
            ),
        )
        .select(SentinelAction::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn find_pending_actions(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<SentinelAction>, crate::Error> {
    assert!(
        fingerprints.len() <= BATCH_ITEMS_MAX,
        "find_pending_actions batch size {} exceeds {BATCH_ITEMS_MAX}",
        fingerprints.len()
    );
    if fingerprints.is_empty() {
        return Ok(Vec::new());
    }
    let unique = unique_sorted(fingerprints);
    let mut rows = Vec::with_capacity(unique.len());
    for chunk in unique.chunks(usize::from(LIST_LIMIT_MAX)) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= usize::from(LIST_LIMIT_MAX));
        let rows_max = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let pending = crate::schema::sentinel_actions::table
            .filter(
                crate::schema::sentinel_actions::fingerprint.eq_any(chunk).and(
                    crate::schema::sentinel_actions::status
                        .eq(crate::types::sentinel::SentinelActionStatus::Enqueued),
                ),
            )
            .order(crate::schema::sentinel_actions::id.asc())
            .select(SentinelAction::as_select())
            .load_at_most(connection, rows_max)
            .await?;
        rows.extend(pending);
    }
    assert!(rows.len() <= unique.len());
    Ok(rows)
}

pub async fn mark_action_succeeded(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SentinelActionId,
    issue: &IssueRef,
    completed_at: time::OffsetDateTime,
) -> Result<Option<SentinelAction>, crate::Error> {
    let monotonic_completed_at = database_schema::sql_functions::greatest_timestamptz(
        crate::schema::sentinel_actions::created_at,
        completed_at,
    )
    .nullable();
    update_action_in_status!(
        connection,
        id,
        crate::types::sentinel::SentinelActionStatus::Enqueued,
        (
            crate::schema::sentinel_actions::status
                .eq(crate::types::sentinel::SentinelActionStatus::Succeeded),
            crate::schema::sentinel_actions::issue_repo.eq(Some(&issue.repo)),
            crate::schema::sentinel_actions::issue_number.eq(Some(issue.number)),
            crate::schema::sentinel_actions::issue_url.eq(Some(&issue.url)),
            crate::schema::sentinel_actions::error_message
                .eq(Option::<crate::types::NonEmptyText>::None),
            crate::schema::sentinel_actions::completed_at.eq(monotonic_completed_at),
        ),
    )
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
    if permanent {
        let monotonic_completed_at = database_schema::sql_functions::greatest_timestamptz(
            crate::schema::sentinel_actions::created_at,
            now,
        )
        .nullable();
        update_action_in_status!(
            connection,
            id,
            crate::types::sentinel::SentinelActionStatus::Enqueued,
            (
                crate::schema::sentinel_actions::status
                    .eq(crate::types::sentinel::SentinelActionStatus::Failed),
                crate::schema::sentinel_actions::error_message.eq(Some(&message)),
                crate::schema::sentinel_actions::completed_at.eq(monotonic_completed_at),
            ),
        )
    } else {
        update_action_in_status!(
            connection,
            id,
            crate::types::sentinel::SentinelActionStatus::Enqueued,
            (
                crate::schema::sentinel_actions::status
                    .eq(crate::types::sentinel::SentinelActionStatus::Enqueued),
                crate::schema::sentinel_actions::error_message.eq(Some(&message)),
                crate::schema::sentinel_actions::completed_at
                    .eq(Option::<time::OffsetDateTime>::None),
            ),
        )
    }
}

fn state_unless_dismissed(
    existing: &SentinelFinding,
    next_state: crate::types::sentinel::SentinelFindingState,
) -> crate::types::sentinel::SentinelFindingState {
    match existing.state {
        crate::types::sentinel::SentinelFindingState::Muted => {
            crate::types::sentinel::SentinelFindingState::Muted
        },
        crate::types::sentinel::SentinelFindingState::ClosedNotPlanned => {
            crate::types::sentinel::SentinelFindingState::ClosedNotPlanned
        },
        crate::types::sentinel::SentinelFindingState::Held
        | crate::types::sentinel::SentinelFindingState::Open
        | crate::types::sentinel::SentinelFindingState::Quiet
        | crate::types::sentinel::SentinelFindingState::ClosedCompleted => next_state,
    }
}

fn quiet_notified_at_for_open(
    next_state: crate::types::sentinel::SentinelFindingState,
    existing_quiet_notified_at: Option<time::OffsetDateTime>,
) -> Option<time::OffsetDateTime> {
    if next_state == crate::types::sentinel::SentinelFindingState::Open {
        None
    } else {
        existing_quiet_notified_at
    }
}

async fn update_github_finding_state(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    next_state: crate::types::sentinel::SentinelFindingState,
    quiet_notified_at: Option<time::OffsetDateTime>,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq(fingerprint)),
    )
    .set((
        crate::schema::sentinel_findings::state.eq(next_state),
        crate::schema::sentinel_findings::issue_updated_at.eq(Some(now)),
        crate::schema::sentinel_findings::hold_reason
            .eq(Option::<crate::types::NonEmptyText>::None),
        crate::schema::sentinel_findings::quiet_notified_at.eq(quiet_notified_at),
        crate::schema::sentinel_findings::updated_at.eq(now),
    ))
    .returning(SentinelFinding::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn apply_github_open(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    issue: &IssueRef,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    let Some(existing) = get_finding_for_update(connection, fingerprint).await? else {
        return Ok(None);
    };
    if existing.issue_repo.is_some() {
        return Ok(Some(existing));
    }
    let next_state =
        state_unless_dismissed(&existing, crate::types::sentinel::SentinelFindingState::Open);
    let next_quiet_notified_at = quiet_notified_at_for_open(next_state, existing.quiet_notified_at);
    diesel::update(
        crate::schema::sentinel_findings::table
            .filter(crate::schema::sentinel_findings::fingerprint.eq(fingerprint)),
    )
    .set((
        crate::schema::sentinel_findings::state.eq(next_state),
        crate::schema::sentinel_findings::issue_repo.eq(Some(&issue.repo)),
        crate::schema::sentinel_findings::issue_number.eq(Some(issue.number)),
        crate::schema::sentinel_findings::issue_url.eq(Some(&issue.url)),
        crate::schema::sentinel_findings::issue_created_at.eq(Some(now)),
        crate::schema::sentinel_findings::issue_updated_at.eq(Some(now)),
        crate::schema::sentinel_findings::hold_reason
            .eq(Option::<crate::types::NonEmptyText>::None),
        crate::schema::sentinel_findings::quiet_notified_at.eq(next_quiet_notified_at),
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
        crate::schema::sentinel_findings::table.filter(
            crate::schema::sentinel_findings::fingerprint
                .eq(fingerprint)
                .and(crate::schema::sentinel_findings::issue_repo.is_not_null()),
        ),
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
    let Some(existing) = get_finding_for_update(connection, fingerprint).await? else {
        return Ok(None);
    };
    if existing.issue_repo.is_none() {
        return Ok(None);
    }
    let next_state =
        state_unless_dismissed(&existing, crate::types::sentinel::SentinelFindingState::Open);
    let next_quiet_notified_at = quiet_notified_at_for_open(next_state, existing.quiet_notified_at);
    update_github_finding_state(connection, fingerprint, next_state, next_quiet_notified_at, now)
        .await
}

pub async fn apply_github_quiet(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    closed: bool,
    now: time::OffsetDateTime,
) -> Result<Option<SentinelFinding>, crate::Error> {
    let Some(existing) = get_finding_for_update(connection, fingerprint).await? else {
        return Ok(None);
    };
    if existing.issue_repo.is_none() {
        return Ok(None);
    }
    if *existing.absent_sweeps == 0 && !closed {
        return apply_github_comment(connection, fingerprint, now).await;
    }
    let quiet_at = (*existing.absent_sweeps > 0).then_some(now);
    let quieted_state = if closed {
        crate::types::sentinel::SentinelFindingState::ClosedCompleted
    } else {
        crate::types::sentinel::SentinelFindingState::Quiet
    };
    let next_state = state_unless_dismissed(&existing, quieted_state);
    update_github_finding_state(connection, fingerprint, next_state, quiet_at, now).await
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

pub async fn unmute_finding(
    connection: &mut crate::WriteConnection<'_>,
    muted: &SentinelFinding,
    until_decided: &crate::types::NonEmptyText,
) -> Result<Option<SentinelFinding>, crate::Error> {
    let muted_state = crate::types::sentinel::SentinelFindingState::Muted;
    let (state, hold_reason) = match (&muted.issue_repo, muted.quiet_notified_at) {
        (Some(_), Some(_)) => (crate::types::sentinel::SentinelFindingState::Quiet, None),
        (Some(_), None) => (crate::types::sentinel::SentinelFindingState::Open, None),
        (None, _) => (crate::types::sentinel::SentinelFindingState::Held, Some(until_decided)),
    };
    let notified_at = muted.quiet_notified_at.filter(|_| muted.issue_repo.is_some());
    diesel::update(
        crate::schema::sentinel_findings::table
            .find(&muted.fingerprint)
            .filter(crate::schema::sentinel_findings::state.eq(muted_state)),
    )
    .set((
        crate::schema::sentinel_findings::state.eq(state),
        crate::schema::sentinel_findings::mute_reason
            .eq(Option::<crate::types::NonEmptyText>::None),
        crate::schema::sentinel_findings::hold_reason.eq(hold_reason),
        crate::schema::sentinel_findings::quiet_notified_at.eq(notified_at),
        crate::schema::sentinel_findings::updated_at.eq(connection.now().get()),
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

    fn repo(text: &str) -> crate::types::sentinel::SentinelRepo {
        text.parse().unwrap()
    }

    fn issue_ref(number: i64) -> crate::queries::sentinel::IssueRef {
        crate::queries::sentinel::IssueRef {
            repo: repo("acme/ops"),
            number: crate::types::PositiveBigint::try_from(number).unwrap(),
            url: crate::types::NonEmptyText::try_from(format!(
                "https://github.com/acme/ops/issues/{number}"
            ))
            .unwrap(),
        }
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
        let fp_muted = fingerprint("aaaa1111bbbb2222");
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
                    (
                        fp_muted.clone(),
                        probe_a.clone(),
                        crate::types::sentinel::SentinelSeverity::Warning,
                    ),
                ] {
                    let row = crate::queries::sentinel::UpsertObservedFinding {
                        fingerprint: fp,
                        probe: p,
                        kind: crate::types::sentinel::SentinelProbeKind::Alert,
                        subject: subject("garimpo"),
                        severity: sev,
                        title: title("alert firing"),
                        state: crate::types::sentinel::SentinelFindingState::Held,
                        issue: None,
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
                let reason =
                    crate::types::NonEmptyText::try_from("known noise".to_owned()).unwrap();
                drop(
                    crate::queries::sentinel::mute_finding(connection, &fp_muted, &reason, now)
                        .await?,
                );

                for step in 0..=crate::queries::sentinel::SIGHTINGS_PER_FINDING_MAX + 5 {
                    let at = now + time::Duration::seconds(i64::from(step));
                    let sighting = crate::queries::sentinel::NewSentinelSighting {
                        fingerprint: fp_a.clone(),
                        seen_at: at,
                        severity: crate::types::sentinel::SentinelSeverity::Warning,
                        title: title("alert firing"),
                        evidence_json: serde_json::json!({ "step": step }),
                    };
                    let inserted = crate::queries::sentinel::insert_sightings_bounded(
                        connection,
                        std::slice::from_ref(&sighting),
                    )
                    .await?;
                    assert_eq!(inserted.len(), 1);
                }

                let incremented = crate::queries::sentinel::increment_absent_sweeps(
                    connection,
                    std::slice::from_ref(&fp_a),
                    std::slice::from_ref(&probe_b),
                    now + time::Duration::minutes(15),
                    crate::queries::sentinel::StopsAt {
                        sweeps_missed: std::num::NonZeroU16::MIN,
                        last_seen: now - time::Duration::SECOND,
                    },
                )
                .await?;
                assert_eq!(incremented, 1);
                Ok(())
            }),
        )
        .await
        .unwrap();

        let (sightings, finding_a, finding_b, finding_c, finding_muted) = Box::pin(crate::within(
            crate::Budget::of(1),
            pool.read(async move |connection| {
                let sightings =
                    crate::queries::sentinel::list_sightings_for_finding(connection, &fp_a).await?;
                let a = crate::queries::sentinel::get_finding(connection, &fp_a).await?.unwrap();
                let b = crate::queries::sentinel::get_finding(connection, &fp_b).await?.unwrap();
                let c = crate::queries::sentinel::get_finding(connection, &fp_c).await?.unwrap();
                let m =
                    crate::queries::sentinel::get_finding(connection, &fp_muted).await?.unwrap();
                Ok((sightings, a, b, c, m))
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
        assert!(!finding_b.stopped);
        assert_eq!(*finding_c.absent_sweeps, 0);
        assert_eq!(*finding_muted.absent_sweeps, 0);
    }

    #[tokio::test]
    async fn a_finding_stops_after_enough_missed_sweeps_and_enough_time_and_can_come_back() {
        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(1).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let start = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let after = |minutes| start + time::Duration::minutes(minutes);
        let fp = fingerprint("0123456789abcdef");
        let written = pool.write(async |connection| {
            let seen = |at| crate::queries::sentinel::UpsertObservedFinding {
                fingerprint: fp.clone(),
                probe: probe("probe-a"),
                kind: crate::types::sentinel::SentinelProbeKind::Metric,
                subject: subject("garimpo"),
                severity: crate::types::sentinel::SentinelSeverity::Warning,
                title: title("a queue is long"),
                state: crate::types::sentinel::SentinelFindingState::Held,
                issue: None,
                hold_reason: None,
                mute_reason: None,
                runbook: None,
                evidence_json: serde_json::json!({ "kind": "metric" }),
                seen_at: at,
            };
            crate::queries::sentinel::upsert_observed_finding(connection, &seen(start)).await?;
            let sweeps_missed = std::num::NonZeroU16::new(2).unwrap();
            for (minutes, counted, missed, stopped) in [
                (10, 1, 1, false),
                (20, 1, 2, false),
                (59, 1, 3, false),
                (60, 1, 4, true),
                (70, 0, 4, true),
            ] {
                let swept_at = after(minutes);
                let stops_at = crate::queries::sentinel::StopsAt {
                    sweeps_missed,
                    last_seen: swept_at - time::Duration::HOUR,
                };
                let updated = crate::queries::sentinel::increment_absent_sweeps(
                    connection,
                    &[],
                    &[],
                    swept_at,
                    stops_at,
                )
                .await?;
                assert_eq!(updated, counted, "{minutes}");
                let row = crate::queries::sentinel::get_finding(connection, &fp).await?.unwrap();
                assert_eq!((*row.absent_sweeps, row.stopped), (missed, stopped), "{minutes}");
            }
            let row = crate::queries::sentinel::get_finding(connection, &fp).await?;
            let resolved = crate::queries::sentinel::upsert_resolved_finding(
                connection,
                &seen(after(75)),
                row.as_ref(),
            )
            .await?;
            assert_eq!((*resolved.absent_sweeps, resolved.stopped), (4, true));
            assert_eq!(resolved.last_seen, after(75));
            assert_eq!(resolved.times_it_came_back_since(start), 0, "a late end is no comeback");
            crate::queries::sentinel::upsert_observed_finding(connection, &seen(after(80))).await
        });
        let back = crate::within(crate::Budget::of(1), written).await.unwrap();
        assert_eq!((*back.absent_sweeps, back.stopped), (0, false));
        assert_eq!(back.active_since, after(80));
        assert_eq!(back.times_it_came_back_since(after(79)), 1);
        assert_eq!(back.times_it_came_back_since(after(80)), 0);
    }

    #[tokio::test]
    async fn sync_and_github_writes_preserve_muted_state_and_action_transitions_are_guarded() {
        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let fp = fingerprint("0123456789abcdef");
        let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();

        crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                let row = crate::queries::sentinel::UpsertObservedFinding {
                    fingerprint: fp.clone(),
                    probe: probe("probe-a"),
                    kind: crate::types::sentinel::SentinelProbeKind::Alert,
                    subject: subject("garimpo"),
                    severity: crate::types::sentinel::SentinelSeverity::Critical,
                    title: title("alert firing"),
                    state: crate::types::sentinel::SentinelFindingState::Held,
                    issue: None,
                    hold_reason: None,
                    mute_reason: None,
                    runbook: None,
                    evidence_json: serde_json::json!({ "kind": "alert" }),
                    seen_at: now,
                };
                drop(crate::queries::sentinel::upsert_observed_finding(connection, &row).await?);
                let reason = crate::types::NonEmptyText::try_from("silenced".to_owned()).unwrap();
                let muted = crate::queries::sentinel::mute_finding(connection, &fp, &reason, now)
                    .await?
                    .unwrap();

                let synced = crate::queries::sentinel::sync_github_issue(
                    connection,
                    muted,
                    &crate::queries::sentinel::SyncGithubIssue {
                        issue: crate::queries::sentinel::IssueLink {
                            reference: issue_ref(7),
                            created_at: now,
                            updated_at: now,
                        },
                        state: crate::queries::sentinel::GithubIssueState::ClosedCompleted,
                    },
                    now + time::Duration::seconds(10),
                )
                .await?;
                assert_eq!(synced.state, crate::types::sentinel::SentinelFindingState::Muted);
                assert_eq!(synced.issue_number, Some(issue_ref(7).number));

                let reopened = crate::queries::sentinel::apply_github_reopen(
                    connection,
                    &fp,
                    now + time::Duration::seconds(20),
                )
                .await?
                .unwrap();
                assert_eq!(reopened.state, crate::types::sentinel::SentinelFindingState::Muted);

                let action = crate::queries::sentinel::insert_action(
                    connection,
                    &crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Open,
                        status: crate::types::sentinel::SentinelActionStatus::Enqueued,
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "op": "open" })),
                        grade: None,
                        explained: false,
                        created_at: now + time::Duration::seconds(30),
                        completed_at: None,
                    },
                )
                .await?;
                let done = crate::queries::sentinel::mark_action_succeeded(
                    connection,
                    action.id,
                    &issue_ref(7),
                    now,
                )
                .await?
                .unwrap();
                assert_eq!(done.status, crate::types::sentinel::SentinelActionStatus::Succeeded);
                assert!(done.completed_at.unwrap() >= done.created_at);

                let second = crate::queries::sentinel::record_action_error(
                    connection,
                    action.id,
                    "late error",
                    true,
                    now + time::Duration::seconds(40),
                )
                .await?;
                assert!(second.is_none());
                Ok(())
            }),
        )
        .await
        .unwrap();
    }

    fn observed_finding(
        fp: crate::types::sentinel::SentinelFingerprint,
        state: crate::types::sentinel::SentinelFindingState,
        seen_at: time::OffsetDateTime,
    ) -> crate::queries::sentinel::UpsertObservedFinding {
        crate::queries::sentinel::UpsertObservedFinding {
            fingerprint: fp,
            probe: probe("probe-a"),
            kind: crate::types::sentinel::SentinelProbeKind::Alert,
            subject: subject("garimpo"),
            severity: crate::types::sentinel::SentinelSeverity::Warning,
            title: title("alert firing"),
            state,
            issue: None,
            hold_reason: None,
            mute_reason: None,
            runbook: None,
            evidence_json: serde_json::json!({ "kind": "alert" }),
            seen_at,
        }
    }

    #[tokio::test]
    async fn github_writes_keep_dismissed_findings_and_move_the_others() {
        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let fp_held = fingerprint("1000000000000001");
        let fp_muted = fingerprint("1000000000000002");
        let fp_not_planned = fingerprint("1000000000000003");
        let fp_missing = fingerprint("1000000000000004");
        let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();

        Box::pin(crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                let mut held = observed_finding(
                    fp_held.clone(),
                    crate::types::sentinel::SentinelFindingState::Held,
                    now,
                );
                held.hold_reason =
                    Some(crate::types::NonEmptyText::try_from("budget".to_owned()).unwrap());
                drop(crate::queries::sentinel::upsert_observed_finding(connection, &held).await?);

                let mut muted = observed_finding(
                    fp_muted.clone(),
                    crate::types::sentinel::SentinelFindingState::Muted,
                    now,
                );
                muted.mute_reason =
                    Some(crate::types::NonEmptyText::try_from("known noise".to_owned()).unwrap());
                drop(crate::queries::sentinel::upsert_observed_finding(connection, &muted).await?);

                let mut not_planned = observed_finding(
                    fp_not_planned.clone(),
                    crate::types::sentinel::SentinelFindingState::ClosedNotPlanned,
                    now,
                );
                not_planned.issue = Some(crate::queries::sentinel::IssueLink {
                    reference: issue_ref(13),
                    created_at: now,
                    updated_at: now,
                });
                drop(
                    crate::queries::sentinel::upsert_observed_finding(connection, &not_planned)
                        .await?,
                );

                assert!(
                    crate::queries::sentinel::apply_github_open(
                        connection,
                        &fp_missing,
                        &issue_ref(1),
                        now,
                    )
                    .await?
                    .is_none()
                );
                assert!(
                    crate::queries::sentinel::apply_github_quiet(
                        connection,
                        &fp_missing,
                        false,
                        now,
                    )
                    .await?
                    .is_none()
                );
                assert!(
                    crate::queries::sentinel::apply_github_quiet(connection, &fp_held, false, now)
                        .await?
                        .is_none()
                );

                let t_open = now + time::Duration::seconds(10);
                let opened = crate::queries::sentinel::apply_github_open(
                    connection,
                    &fp_held,
                    &issue_ref(11),
                    t_open,
                )
                .await?
                .unwrap();
                assert_eq!(opened.state, crate::types::sentinel::SentinelFindingState::Open);
                assert_eq!(opened.issue_number, Some(issue_ref(11).number));
                assert!(opened.hold_reason.is_none());
                assert!(opened.quiet_notified_at.is_none());
                assert_eq!(opened.updated_at, t_open);

                let second_open = crate::queries::sentinel::apply_github_open(
                    connection,
                    &fp_held,
                    &issue_ref(99),
                    now + time::Duration::seconds(20),
                )
                .await?
                .unwrap();
                assert_eq!(second_open, opened);

                let muted_opened = crate::queries::sentinel::apply_github_open(
                    connection,
                    &fp_muted,
                    &issue_ref(12),
                    t_open,
                )
                .await?
                .unwrap();
                assert_eq!(muted_opened.state, crate::types::sentinel::SentinelFindingState::Muted);
                assert_eq!(muted_opened.issue_number, Some(issue_ref(12).number));

                let not_planned_opened = crate::queries::sentinel::apply_github_open(
                    connection,
                    &fp_not_planned,
                    &issue_ref(98),
                    t_open,
                )
                .await?
                .unwrap();
                assert_eq!(
                    not_planned_opened.state,
                    crate::types::sentinel::SentinelFindingState::ClosedNotPlanned
                );
                assert_eq!(not_planned_opened.issue_number, Some(issue_ref(13).number));

                let t_comment = now + time::Duration::seconds(30);
                let commented = crate::queries::sentinel::apply_github_quiet(
                    connection, &fp_held, false, t_comment,
                )
                .await?
                .unwrap();
                assert_eq!(commented.state, crate::types::sentinel::SentinelFindingState::Open);
                assert!(commented.quiet_notified_at.is_none());
                assert_eq!(commented.issue_updated_at, Some(t_comment));
                assert_eq!(commented.updated_at, t_comment);

                let bumped = crate::queries::sentinel::increment_absent_sweeps(
                    connection,
                    &[],
                    &[],
                    now + time::Duration::minutes(1),
                    crate::queries::sentinel::StopsAt {
                        sweeps_missed: std::num::NonZeroU16::MIN,
                        last_seen: now - time::Duration::SECOND,
                    },
                )
                .await?;
                assert_eq!(bumped, 1);

                let t_quiet = now + time::Duration::seconds(40);
                let quieted = crate::queries::sentinel::apply_github_quiet(
                    connection, &fp_held, false, t_quiet,
                )
                .await?
                .unwrap();
                assert_eq!(quieted.state, crate::types::sentinel::SentinelFindingState::Quiet);
                assert_eq!(quieted.quiet_notified_at, Some(t_quiet));
                assert_eq!(quieted.issue_updated_at, Some(t_quiet));

                let t_closed = now + time::Duration::seconds(50);
                let closed = crate::queries::sentinel::apply_github_quiet(
                    connection, &fp_held, true, t_closed,
                )
                .await?
                .unwrap();
                assert_eq!(
                    closed.state,
                    crate::types::sentinel::SentinelFindingState::ClosedCompleted
                );
                assert_eq!(closed.quiet_notified_at, Some(t_closed));

                let t_reopened = now + time::Duration::seconds(60);
                let reopened =
                    crate::queries::sentinel::apply_github_reopen(connection, &fp_held, t_reopened)
                        .await?
                        .unwrap();
                assert_eq!(reopened.state, crate::types::sentinel::SentinelFindingState::Open);
                assert!(reopened.quiet_notified_at.is_none());
                assert_eq!(reopened.issue_updated_at, Some(t_reopened));
                assert_eq!(reopened.updated_at, t_reopened);

                let muted_closed = crate::queries::sentinel::apply_github_quiet(
                    connection, &fp_muted, true, t_closed,
                )
                .await?
                .unwrap();
                assert_eq!(muted_closed.state, crate::types::sentinel::SentinelFindingState::Muted);

                let not_planned_closed = crate::queries::sentinel::apply_github_quiet(
                    connection,
                    &fp_not_planned,
                    true,
                    t_closed,
                )
                .await?
                .unwrap();
                assert_eq!(
                    not_planned_closed.state,
                    crate::types::sentinel::SentinelFindingState::ClosedNotPlanned
                );
                assert!(not_planned_closed.quiet_notified_at.is_none());

                let not_planned_reopened = crate::queries::sentinel::apply_github_reopen(
                    connection,
                    &fp_not_planned,
                    t_reopened,
                )
                .await?
                .unwrap();
                assert_eq!(
                    not_planned_reopened.state,
                    crate::types::sentinel::SentinelFindingState::ClosedNotPlanned
                );
                Ok(())
            }),
        ))
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn upsert_finding_conflict_updates_shared_columns_and_keeps_last_seen_monotonic() {
        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let fp = fingerprint("2000000000000001");
        let t1 = time::OffsetDateTime::from_unix_timestamp(1_800_000_100).unwrap();
        let t0 = t1 - time::Duration::seconds(30);
        let t2 = t1 + time::Duration::seconds(60);

        Box::pin(crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                let mut initial = observed_finding(
                    fp.clone(),
                    crate::types::sentinel::SentinelFindingState::Held,
                    t1,
                );
                initial.hold_reason =
                    Some(crate::types::NonEmptyText::try_from("budget".to_owned()).unwrap());
                let inserted =
                    crate::queries::sentinel::upsert_observed_finding(connection, &initial).await?;
                assert_eq!(inserted.first_seen, t1);
                assert_eq!(inserted.last_seen, t1);
                assert_eq!(inserted.hold_reason, initial.hold_reason);
                assert_eq!(*inserted.absent_sweeps, 0);

                let updated_input = crate::queries::sentinel::UpsertObservedFinding {
                    fingerprint: fp.clone(),
                    probe: probe("probe-b"),
                    kind: crate::types::sentinel::SentinelProbeKind::Metric,
                    subject: subject("worker"),
                    severity: crate::types::sentinel::SentinelSeverity::Critical,
                    title: title("queue backed up"),
                    state: crate::types::sentinel::SentinelFindingState::Open,
                    issue: Some(crate::queries::sentinel::IssueLink {
                        reference: issue_ref(42),
                        created_at: t0,
                        updated_at: t1,
                    }),
                    hold_reason: None,
                    mute_reason: None,
                    runbook: Some(
                        crate::types::NonEmptyText::try_from("https://runbook.example".to_owned())
                            .unwrap(),
                    ),
                    evidence_json: serde_json::json!({ "depth": 99 }),
                    seen_at: t0,
                };
                let updated =
                    crate::queries::sentinel::upsert_observed_finding(connection, &updated_input)
                        .await?;
                assert_eq!(updated.first_seen, t1);
                assert_eq!(updated.last_seen, t1);
                assert_eq!(updated.probe, probe("probe-b"));
                assert_eq!(updated.kind, crate::types::sentinel::SentinelProbeKind::Metric);
                assert_eq!(updated.subject, subject("worker"));
                assert_eq!(updated.severity, crate::types::sentinel::SentinelSeverity::Critical);
                assert_eq!(updated.title, title("queue backed up"));
                assert_eq!(updated.state, crate::types::sentinel::SentinelFindingState::Open);
                assert_eq!(updated.issue_link(), updated_input.issue);
                assert!(updated.hold_reason.is_none());
                assert!(updated.mute_reason.is_none());
                assert_eq!(updated.runbook, updated_input.runbook);
                assert_eq!(updated.evidence_json, serde_json::json!({ "depth": 99 }));
                assert_eq!(*updated.absent_sweeps, 0);

                let mut newer = updated_input;
                newer.seen_at = t2;
                let resolved = crate::queries::sentinel::upsert_resolved_finding(
                    connection,
                    &newer,
                    Some(&updated),
                )
                .await?;
                assert_eq!(resolved.first_seen, t1);
                assert_eq!(resolved.last_seen, t2);
                assert_eq!(*resolved.absent_sweeps, 1);
                assert!(resolved.quiet_notified_at.is_none());

                let quieted =
                    crate::queries::sentinel::apply_github_quiet(connection, &fp, false, t2)
                        .await?
                        .unwrap();
                assert_eq!(quieted.quiet_notified_at, Some(t2));
                let mut muted = newer;
                muted.state = crate::types::sentinel::SentinelFindingState::Muted;
                muted.mute_reason =
                    Some(crate::types::NonEmptyText::try_from("known noise".to_owned()).unwrap());
                let resolved_again = crate::queries::sentinel::upsert_resolved_finding(
                    connection,
                    &muted,
                    Some(&quieted),
                )
                .await?;
                assert_eq!(resolved_again.state, muted.state);
                assert_eq!(resolved_again.mute_reason, muted.mute_reason);
                assert_eq!(resolved_again.quiet_notified_at, Some(t2));
                let observed_again =
                    crate::queries::sentinel::upsert_observed_finding(connection, &muted).await?;
                assert_eq!(*observed_again.absent_sweeps, 0);
                assert!(observed_again.quiet_notified_at.is_none());
                Ok(())
            }),
        ))
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn waiting_suggestion_queries_suggestion_updates_and_action_errors() {
        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let fp_a = fingerprint("3000000000000001");
        let fp_b = fingerprint("3000000000000002");
        let fp_c = fingerprint("3000000000000003");
        let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();

        let (open_suggestion_id, comment_suggestion_id, enqueued_action_id) = crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                for fp in [&fp_a, &fp_b, &fp_c] {
                    let row = observed_finding(
                        fp.clone(),
                        crate::types::sentinel::SentinelFindingState::Held,
                        now,
                    );
                    drop(
                        crate::queries::sentinel::upsert_observed_finding(connection, &row).await?,
                    );
                }

                let open_suggestion = crate::queries::sentinel::insert_action(
                    connection,
                    &crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp_a.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Open,
                        status: crate::types::sentinel::SentinelActionStatus::Suggested,
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "v": 1 })),
                        grade: None,
                        explained: false,
                        created_at: now,
                        completed_at: None,
                    },
                )
                .await?;

                let comment_suggestion = crate::queries::sentinel::insert_action(
                    connection,
                    &crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp_b.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Comment,
                        status: crate::types::sentinel::SentinelActionStatus::Suggested,
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "v": 1 })),
                        grade: None,
                        explained: false,
                        created_at: now + time::Duration::seconds(1),
                        completed_at: None,
                    },
                )
                .await?;

                drop(
                    crate::queries::sentinel::insert_action(
                        connection,
                        &crate::queries::sentinel::NewSentinelAction {
                            fingerprint: fp_c.clone(),
                            kind: crate::types::sentinel::SentinelActionKind::Quiet,
                            status: crate::types::sentinel::SentinelActionStatus::Withdrawn,
                            reason: Some(
                                crate::types::NonEmptyText::try_from("superseded".to_owned())
                                    .unwrap(),
                            ),
                            issue: None,
                            payload_json: Some(serde_json::json!({ "v": 1 })),
                            grade: None,
                            explained: false,
                            created_at: now + time::Duration::seconds(2),
                            completed_at: Some(now + time::Duration::seconds(3)),
                        },
                    )
                    .await?,
                );

                let enqueued_action = crate::queries::sentinel::insert_action(
                    connection,
                    &crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp_c.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Open,
                        status: crate::types::sentinel::SentinelActionStatus::Enqueued,
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "op": "open" })),
                        grade: None,
                        explained: false,
                        created_at: now + time::Duration::seconds(30),
                        completed_at: None,
                    },
                )
                .await?;

                Ok((open_suggestion.id, comment_suggestion.id, enqueued_action.id))
            }),
        )
        .await
        .unwrap();

        let (waiting, kinds, subset, suggested_page) = crate::within(
            crate::Budget::of(1),
            pool.read(async |connection| {
                let waiting =
                    crate::queries::sentinel::list_waiting_suggestions(connection).await?;
                let kinds = crate::queries::sentinel::list_waiting_kinds(connection).await?;
                let subset = crate::queries::sentinel::waiting_suggestions_for(
                    connection,
                    &[fp_b.clone(), fp_c.clone()],
                )
                .await?;
                let page = crate::queries::sentinel::list_findings(
                    connection,
                    &crate::queries::sentinel::ListFindingsFilter {
                        suggested_only: true,
                        ..crate::queries::sentinel::ListFindingsFilter::default()
                    },
                    std::num::NonZeroU16::new(10).unwrap(),
                )
                .await?;
                Ok((waiting, kinds, subset, page))
            }),
        )
        .await
        .unwrap();

        assert_eq!(waiting.len(), 2);
        assert_eq!(waiting[0].id, open_suggestion_id);
        assert_eq!(waiting[1].id, comment_suggestion_id);
        assert_eq!(kinds.len(), 2);
        assert_eq!(kinds[0].id, open_suggestion_id);
        assert_eq!(kinds[0].kind, crate::types::sentinel::SentinelActionKind::Open);
        assert_eq!(kinds[1].id, comment_suggestion_id);
        assert_eq!(kinds[1].kind, crate::types::sentinel::SentinelActionKind::Comment);
        assert_eq!(subset.len(), 1);
        assert_eq!(subset[0].id, comment_suggestion_id);
        assert_eq!(suggested_page.findings.len(), 2);
        assert!(suggested_page.findings.iter().all(|row| row.fingerprint != fp_c));

        crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                let refreshed = crate::queries::sentinel::refresh_suggestion(
                    connection,
                    open_suggestion_id,
                    &serde_json::json!({ "v": 2 }),
                    Some(&issue_ref(5)),
                )
                .await?
                .unwrap();
                assert_eq!(
                    refreshed.status,
                    crate::types::sentinel::SentinelActionStatus::Suggested
                );
                assert_eq!(refreshed.payload_json, Some(serde_json::json!({ "v": 2 })));
                assert_eq!(refreshed.issue_number, Some(issue_ref(5).number));

                let queued = crate::queries::sentinel::queue_suggestion(
                    connection,
                    open_suggestion_id,
                    &serde_json::json!({ "v": 3 }),
                )
                .await?
                .unwrap();
                assert_eq!(queued.status, crate::types::sentinel::SentinelActionStatus::Enqueued);
                assert_eq!(queued.payload_json, Some(serde_json::json!({ "v": 3 })));
                assert!(
                    crate::queries::sentinel::queue_suggestion(
                        connection,
                        open_suggestion_id,
                        &serde_json::json!({ "v": 4 }),
                    )
                    .await?
                    .is_none()
                );

                let withdraw_reason =
                    crate::types::NonEmptyText::try_from("resolved".to_owned()).unwrap();
                let withdrawn = crate::queries::sentinel::withdraw_suggestion(
                    connection,
                    comment_suggestion_id,
                    &withdraw_reason,
                )
                .await?
                .unwrap();
                assert_eq!(
                    withdrawn.status,
                    crate::types::sentinel::SentinelActionStatus::Withdrawn
                );
                assert_eq!(withdrawn.reason.as_ref(), Some(&withdraw_reason));
                assert!(withdrawn.completed_at.unwrap() >= withdrawn.created_at);
                assert!(
                    crate::queries::sentinel::withdraw_suggestion(
                        connection,
                        comment_suggestion_id,
                        &withdraw_reason,
                    )
                    .await?
                    .is_none()
                );

                let retryable = crate::queries::sentinel::record_action_error(
                    connection,
                    enqueued_action_id,
                    "temporary failure",
                    false,
                    now + time::Duration::seconds(35),
                )
                .await?
                .unwrap();
                assert_eq!(
                    retryable.status,
                    crate::types::sentinel::SentinelActionStatus::Enqueued
                );
                assert_eq!(retryable.error_message.as_deref(), Some("temporary failure"));
                assert!(retryable.completed_at.is_none());

                let permanent = crate::queries::sentinel::record_action_error(
                    connection,
                    enqueued_action_id,
                    "permanent failure",
                    true,
                    now,
                )
                .await?
                .unwrap();
                assert_eq!(permanent.status, crate::types::sentinel::SentinelActionStatus::Failed);
                assert_eq!(permanent.error_message.as_deref(), Some("permanent failure"));
                assert_eq!(permanent.completed_at, Some(permanent.created_at));

                assert!(
                    crate::queries::sentinel::record_action_error(
                        connection,
                        enqueued_action_id,
                        "after permanent",
                        false,
                        now + time::Duration::seconds(60),
                    )
                    .await?
                    .is_none()
                );
                Ok(())
            }),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn batched_sentinel_queries_lock_read_insert_prune_and_withdraw() {
        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
        )
        .unwrap();
        let fp_a = fingerprint("4000000000000001");
        let fp_b = fingerprint("4000000000000002");
        let fp_c = fingerprint("4000000000000003");
        let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();

        Box::pin(crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                assert_eq!(
                    crate::queries::sentinel::get_findings_for_update(connection, &[]).await?,
                    Vec::new()
                );
                assert_eq!(
                    crate::queries::sentinel::find_pending_actions(connection, &[]).await?,
                    Vec::new()
                );
                assert_eq!(
                    crate::queries::sentinel::latest_actions_for(connection, &[]).await?,
                    Vec::new()
                );
                assert_eq!(
                    crate::queries::sentinel::insert_sightings_bounded(connection, &[]).await?,
                    Vec::new()
                );
                assert_eq!(
                    crate::queries::sentinel::insert_actions(connection, &[]).await?,
                    Vec::new()
                );
                let empty_reason = crate::types::NonEmptyText::try_from("none".to_owned()).unwrap();
                assert_eq!(
                    crate::queries::sentinel::withdraw_suggestions(connection, &[], &empty_reason)
                        .await?,
                    Vec::new()
                );

                for fp in [&fp_c, &fp_a, &fp_b] {
                    let row = observed_finding(
                        fp.clone(),
                        crate::types::sentinel::SentinelFindingState::Held,
                        now,
                    );
                    drop(
                        crate::queries::sentinel::upsert_observed_finding(connection, &row).await?,
                    );
                }

                let locked = crate::queries::sentinel::get_findings_for_update(
                    connection,
                    &[fp_c.clone(), fp_a.clone(), fp_c.clone(), fp_b.clone()],
                )
                .await?;
                let locked_fps: Vec<_> = locked.into_iter().map(|row| row.fingerprint).collect();
                assert_eq!(locked_fps, vec![fp_a.clone(), fp_b.clone(), fp_c.clone()]);

                let sightings: Vec<_> = (0..crate::queries::sentinel::SIGHTINGS_PER_FINDING_MAX
                    + 5)
                    .flat_map(|step| {
                        let at = now + time::Duration::seconds(i64::from(step));
                        [&fp_a, &fp_b].into_iter().map(move |fp| {
                            crate::queries::sentinel::NewSentinelSighting {
                                fingerprint: fp.clone(),
                                seen_at: at,
                                severity: crate::types::sentinel::SentinelSeverity::Warning,
                                title: title("alert firing"),
                                evidence_json: serde_json::json!({ "step": step }),
                            }
                        })
                    })
                    .collect();
                let inserted_ids =
                    crate::queries::sentinel::insert_sightings_bounded(connection, &sightings)
                        .await?;
                assert_eq!(inserted_ids.len(), sightings.len());

                let sightings_a =
                    crate::queries::sentinel::list_sightings_for_finding(connection, &fp_a).await?;
                let sightings_b =
                    crate::queries::sentinel::list_sightings_for_finding(connection, &fp_b).await?;
                let max_sightings =
                    usize::from(crate::queries::sentinel::SIGHTINGS_PER_FINDING_MAX);
                assert_eq!(sightings_a.len(), max_sightings);
                assert_eq!(sightings_b.len(), max_sightings);
                assert_eq!(sightings_a[0].evidence_json, serde_json::json!({ "step": 54 }));
                assert_eq!(
                    sightings_a[max_sightings - 1].evidence_json,
                    serde_json::json!({ "step": 5 })
                );

                let hold_reason =
                    crate::types::NonEmptyText::try_from("budget".to_owned()).unwrap();
                let batch_actions = vec![
                    crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp_a.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Hold,
                        status: crate::types::sentinel::SentinelActionStatus::Recorded,
                        reason: Some(hold_reason.clone()),
                        issue: None,
                        payload_json: None,
                        grade: None,
                        explained: false,
                        created_at: now,
                        completed_at: Some(now),
                    },
                    crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp_b.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Open,
                        status: crate::types::sentinel::SentinelActionStatus::Suggested,
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "op": "open" })),
                        grade: None,
                        explained: false,
                        created_at: now + time::Duration::seconds(1),
                        completed_at: None,
                    },
                    crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp_c.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Open,
                        status: crate::types::sentinel::SentinelActionStatus::Suggested,
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "op": "open" })),
                        grade: None,
                        explained: false,
                        created_at: now + time::Duration::seconds(2),
                        completed_at: None,
                    },
                    crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp_a.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Keep,
                        status: crate::types::sentinel::SentinelActionStatus::Recorded,
                        reason: None,
                        issue: None,
                        payload_json: None,
                        grade: None,
                        explained: false,
                        created_at: now + time::Duration::seconds(3),
                        completed_at: Some(now + time::Duration::seconds(3)),
                    },
                    crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp_b.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::FileIssue,
                        status: crate::types::sentinel::SentinelActionStatus::Enqueued,
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "op": "open" })),
                        grade: None,
                        explained: false,
                        created_at: now + time::Duration::seconds(4),
                        completed_at: None,
                    },
                ];
                let inserted_actions =
                    crate::queries::sentinel::insert_actions(connection, &batch_actions).await?;
                assert_eq!(inserted_actions.len(), 5);
                assert_eq!(inserted_actions[0].fingerprint, fp_a);
                assert_eq!(
                    inserted_actions[3].kind,
                    crate::types::sentinel::SentinelActionKind::Keep
                );

                let pending = crate::queries::sentinel::find_pending_actions(
                    connection,
                    &[fp_c.clone(), fp_a.clone(), fp_b.clone()],
                )
                .await?;
                assert_eq!(pending.len(), 1);
                assert_eq!(pending[0].id, inserted_actions[4].id);

                let latest = crate::queries::sentinel::latest_actions_for(
                    connection,
                    &[fp_c.clone(), fp_a.clone(), fp_b.clone()],
                )
                .await?;
                let latest_by_fp: std::collections::BTreeMap<_, _> =
                    latest.into_iter().map(|row| (row.fingerprint.clone(), row.id)).collect();
                assert_eq!(latest_by_fp.get(&fp_a), Some(&inserted_actions[3].id));
                assert_eq!(latest_by_fp.get(&fp_b), Some(&inserted_actions[4].id));
                assert_eq!(latest_by_fp.get(&fp_c), Some(&inserted_actions[2].id));

                let reason =
                    crate::types::NonEmptyText::try_from("the finding was snoozed".to_owned())
                        .unwrap();
                let withdrawn = crate::queries::sentinel::withdraw_suggestions(
                    connection,
                    &[inserted_actions[1].id, inserted_actions[2].id, inserted_actions[0].id],
                    &reason,
                )
                .await?;
                assert_eq!(withdrawn.len(), 2);
                assert!(withdrawn.iter().all(|row| {
                    row.status == crate::types::sentinel::SentinelActionStatus::Withdrawn
                        && row.reason.as_ref() == Some(&reason)
                }));
                Ok(())
            }),
        ))
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn batched_sentinel_queries_handle_multiple_chunks_and_fair_pruning() {
        use crate::Run as _;
        use diesel::expression_methods::ExpressionMethods as _;
        use diesel::query_dsl::QueryDsl as _;

        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap(),
        )
        .unwrap();
        let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let count = usize::from(crate::queries::sentinel::LIST_LIMIT_MAX) + 5;
        let fingerprints: Vec<_> =
            (0..count).map(|index| fingerprint(&format!("500000000000{index:04x}"))).collect();

        Box::pin(crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                for fp in &fingerprints {
                    let row = observed_finding(
                        fp.clone(),
                        crate::types::sentinel::SentinelFindingState::Held,
                        now,
                    );
                    drop(
                        crate::queries::sentinel::upsert_observed_finding(connection, &row).await?,
                    );
                }

                let mut reversed = fingerprints.clone();
                reversed.reverse();
                let locked =
                    crate::queries::sentinel::get_findings_for_update(connection, &reversed)
                        .await?;
                let locked_fps: Vec<_> = locked.into_iter().map(|row| row.fingerprint).collect();
                assert_eq!(locked_fps, fingerprints);

                let actions: Vec<_> = fingerprints
                    .iter()
                    .enumerate()
                    .map(|(index, fp)| crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Open,
                        status: crate::types::sentinel::SentinelActionStatus::Suggested,
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "index": index })),
                        grade: None,
                        explained: false,
                        created_at: now,
                        completed_at: None,
                    })
                    .collect();
                let inserted_actions =
                    crate::queries::sentinel::insert_actions(connection, &actions).await?;
                assert_eq!(inserted_actions.len(), count);

                let latest =
                    crate::queries::sentinel::latest_actions_for(connection, &reversed).await?;
                assert_eq!(latest.len(), count);

                let action_ids: Vec<_> = inserted_actions.iter().map(|row| row.id).collect();
                let reason =
                    crate::types::NonEmptyText::try_from("chunk withdraw".to_owned()).unwrap();
                let withdrawn = crate::queries::sentinel::withdraw_suggestions(
                    connection,
                    &action_ids,
                    &reason,
                )
                .await?;
                assert_eq!(withdrawn.len(), count);

                let pending_actions: Vec<_> = fingerprints
                    .iter()
                    .enumerate()
                    .map(|(index, fp)| crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::FileIssue,
                        status: crate::types::sentinel::SentinelActionStatus::Enqueued,
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "pending": index })),
                        grade: None,
                        explained: false,
                        created_at: now + time::Duration::seconds(1),
                        completed_at: None,
                    })
                    .collect();
                drop(crate::queries::sentinel::insert_actions(connection, &pending_actions).await?);
                let pending =
                    crate::queries::sentinel::find_pending_actions(connection, &reversed).await?;
                assert_eq!(pending.len(), count);

                let bloated = &fingerprints[0];
                let neighbor = &fingerprints[1];
                let keep = usize::from(crate::queries::sentinel::SIGHTINGS_PER_FINDING_MAX);
                let bloat_total =
                    keep + usize::from(crate::queries::sentinel::SIGHTINGS_PRUNE_BATCH_MAX) + 20;
                let bloat_values: Vec<_> = (0..bloat_total)
                    .map(|step| {
                        let at = now + time::Duration::seconds(i64::try_from(step).unwrap());
                        (
                            crate::schema::sentinel_sightings::fingerprint.eq(bloated),
                            crate::schema::sentinel_sightings::seen_at.eq(at),
                            crate::schema::sentinel_sightings::severity
                                .eq(crate::types::sentinel::SentinelSeverity::Warning),
                            crate::schema::sentinel_sightings::title.eq(title("bloated")),
                            crate::schema::sentinel_sightings::evidence_json
                                .eq(serde_json::json!({ "step": step })),
                        )
                    })
                    .collect();
                for chunk in
                    bloat_values.chunks(usize::from(crate::queries::sentinel::LIST_LIMIT_MAX))
                {
                    diesel::insert_into(crate::schema::sentinel_sightings::table)
                        .values(chunk)
                        .execute_exact(connection, chunk.len())
                        .await?;
                }
                let neighbor_seed: Vec<_> = (0..keep)
                    .map(|step| crate::queries::sentinel::NewSentinelSighting {
                        fingerprint: neighbor.clone(),
                        seen_at: now + time::Duration::seconds(i64::try_from(step).unwrap()),
                        severity: crate::types::sentinel::SentinelSeverity::Warning,
                        title: title("neighbor"),
                        evidence_json: serde_json::json!({ "step": step }),
                    })
                    .collect();
                drop(
                    crate::queries::sentinel::insert_sightings_bounded(connection, &neighbor_seed)
                        .await?,
                );
                let pair_sightings = vec![
                    crate::queries::sentinel::NewSentinelSighting {
                        fingerprint: bloated.clone(),
                        seen_at: now + time::Duration::hours(1),
                        severity: crate::types::sentinel::SentinelSeverity::Warning,
                        title: title("bloated latest"),
                        evidence_json: serde_json::json!({ "latest": true }),
                    },
                    crate::queries::sentinel::NewSentinelSighting {
                        fingerprint: neighbor.clone(),
                        seen_at: now + time::Duration::hours(1),
                        severity: crate::types::sentinel::SentinelSeverity::Warning,
                        title: title("neighbor latest"),
                        evidence_json: serde_json::json!({ "latest": true }),
                    },
                ];
                let inserted_pair =
                    crate::queries::sentinel::insert_sightings_bounded(connection, &pair_sightings)
                        .await?;
                assert_eq!(inserted_pair.len(), 2);

                let neighbor_count: i64 = crate::schema::sentinel_sightings::table
                    .filter(crate::schema::sentinel_sightings::fingerprint.eq(neighbor))
                    .count()
                    .load_one(connection)
                    .await?;
                assert_eq!(neighbor_count, i64::try_from(keep).unwrap());

                let bloated_count: i64 = crate::schema::sentinel_sightings::table
                    .filter(crate::schema::sentinel_sightings::fingerprint.eq(bloated))
                    .count()
                    .load_one(connection)
                    .await?;
                let expected_bloated = bloat_total + 1
                    - usize::from(crate::queries::sentinel::SIGHTINGS_PRUNE_BATCH_MAX);
                assert_eq!(bloated_count, i64::try_from(expected_bloated).unwrap());

                let bloated_top =
                    crate::queries::sentinel::list_sightings_for_finding(connection, bloated)
                        .await?;
                assert_eq!(bloated_top[0].evidence_json, serde_json::json!({ "latest": true }));
                Ok(())
            }),
        ))
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn batch_sync_upsert_explanation_and_refresh_handle_empty_single_and_multi_chunk() {
        let test_db = crate::testing::test_database().await;
        let pool = crate::testing::pool(
            test_db.url(),
            std::num::NonZeroU16::new(4).unwrap(),
            crate::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap(),
        )
        .unwrap();
        let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let earlier = now - time::Duration::minutes(5);
        let later = now + time::Duration::minutes(5);
        let count = usize::from(crate::queries::sentinel::LIST_LIMIT_MAX) + 5;
        let fingerprints: Vec<_> =
            (0..count).map(|index| fingerprint(&format!("600000000000{index:04x}"))).collect();

        Box::pin(crate::within(
            crate::Budget::of(1),
            pool.write(async |connection| {
                assert_eq!(
                    crate::queries::sentinel::upsert_observed_findings(connection, &[]).await?,
                    Vec::new()
                );
                assert_eq!(
                    crate::queries::sentinel::sync_github_issues(connection, &[], now).await?,
                    Vec::new()
                );
                crate::queries::sentinel::replace_explanations(connection, &[]).await?;
                assert_eq!(
                    crate::queries::sentinel::refresh_suggestions(connection, &[]).await?,
                    Vec::new()
                );

                let single_fp = fingerprint("6fffffffffffffff");
                let single_row = observed_finding(
                    single_fp.clone(),
                    crate::types::sentinel::SentinelFindingState::Held,
                    now,
                );
                let single_upserted = crate::queries::sentinel::upsert_observed_findings(
                    connection,
                    std::slice::from_ref(&single_row),
                )
                .await?;
                assert_eq!(single_upserted.len(), 1);
                assert_eq!(single_upserted[0].first_seen, now);
                assert_eq!(single_upserted[0].last_seen, now);

                let older_row = observed_finding(
                    single_fp.clone(),
                    crate::types::sentinel::SentinelFindingState::Held,
                    earlier,
                );
                let monotonic = crate::queries::sentinel::upsert_observed_findings(
                    connection,
                    std::slice::from_ref(&older_row),
                )
                .await?;
                assert_eq!(monotonic[0].first_seen, now);
                assert_eq!(monotonic[0].last_seen, now);
                assert_eq!(*monotonic[0].absent_sweeps, 0);

                let single_sync = crate::queries::sentinel::GithubIssueSync {
                    existing: monotonic[0].clone(),
                    sync: crate::queries::sentinel::SyncGithubIssue {
                        issue: crate::queries::sentinel::IssueLink {
                            reference: issue_ref(9001),
                            created_at: earlier,
                            updated_at: now,
                        },
                        state: crate::queries::sentinel::GithubIssueState::Open,
                    },
                };
                let synced_once = crate::queries::sentinel::sync_github_issues(
                    connection,
                    std::slice::from_ref(&single_sync),
                    later,
                )
                .await?;
                assert_eq!(synced_once.len(), 1);
                assert_eq!(
                    synced_once[0].state,
                    crate::types::sentinel::SentinelFindingState::Open
                );
                assert_eq!(synced_once[0].issue_number, Some(issue_ref(9001).number));

                let unchanged_sync = crate::queries::sentinel::GithubIssueSync {
                    existing: synced_once[0].clone(),
                    sync: single_sync.sync.clone(),
                };
                let synced_again = crate::queries::sentinel::sync_github_issues(
                    connection,
                    std::slice::from_ref(&unchanged_sync),
                    later + time::Duration::seconds(10),
                )
                .await?;
                assert_eq!(synced_again, Vec::new());

                let single_explanation = crate::queries::sentinel::ReplaceExplanation {
                    fingerprint: single_fp.clone(),
                    explanation: Some(serde_json::json!({ "single": true })),
                };
                crate::queries::sentinel::replace_explanations(
                    connection,
                    std::slice::from_ref(&single_explanation),
                )
                .await?;
                let stored_single =
                    crate::queries::sentinel::explanation_of(connection, &single_fp).await?;
                assert_eq!(
                    stored_single.map(|row| row.explanation_json),
                    Some(serde_json::json!({ "single": true }))
                );
                let delete_single = crate::queries::sentinel::ReplaceExplanation {
                    fingerprint: single_fp.clone(),
                    explanation: None,
                };
                crate::queries::sentinel::replace_explanations(
                    connection,
                    std::slice::from_ref(&delete_single),
                )
                .await?;
                assert!(
                    crate::queries::sentinel::explanation_of(connection, &single_fp)
                        .await?
                        .is_none()
                );

                let batch_findings: Vec<_> = fingerprints
                    .iter()
                    .map(|fp| {
                        observed_finding(
                            fp.clone(),
                            crate::types::sentinel::SentinelFindingState::Held,
                            now,
                        )
                    })
                    .collect();
                let upserted_batch =
                    crate::queries::sentinel::upsert_observed_findings(connection, &batch_findings)
                        .await?;
                assert_eq!(upserted_batch.len(), count);

                let sync_batch: Vec<_> = upserted_batch
                    .iter()
                    .enumerate()
                    .map(|(index, existing)| crate::queries::sentinel::GithubIssueSync {
                        existing: existing.clone(),
                        sync: crate::queries::sentinel::SyncGithubIssue {
                            issue: crate::queries::sentinel::IssueLink {
                                reference: issue_ref(i64::try_from(index + 1).unwrap()),
                                created_at: earlier,
                                updated_at: now,
                            },
                            state: if index % 2 == 0 {
                                crate::queries::sentinel::GithubIssueState::Open
                            } else {
                                crate::queries::sentinel::GithubIssueState::ClosedCompleted
                            },
                        },
                    })
                    .collect();
                let synced_batch =
                    crate::queries::sentinel::sync_github_issues(connection, &sync_batch, later)
                        .await?;
                assert_eq!(synced_batch.len(), count);

                let explanation_batch: Vec<_> = fingerprints
                    .iter()
                    .enumerate()
                    .map(|(index, fp)| crate::queries::sentinel::ReplaceExplanation {
                        fingerprint: fp.clone(),
                        explanation: Some(serde_json::json!({ "index": index })),
                    })
                    .collect();
                crate::queries::sentinel::replace_explanations(connection, &explanation_batch)
                    .await?;
                let first_explanation =
                    crate::queries::sentinel::explanation_of(connection, &fingerprints[0])
                        .await?
                        .unwrap();
                assert_eq!(first_explanation.explanation_json, serde_json::json!({ "index": 0 }));

                let mixed_explanations: Vec<_> = fingerprints
                    .iter()
                    .enumerate()
                    .map(|(index, fp)| crate::queries::sentinel::ReplaceExplanation {
                        fingerprint: fp.clone(),
                        explanation: if index % 2 == 0 {
                            Some(serde_json::json!({ "updated": index }))
                        } else {
                            None
                        },
                    })
                    .collect();
                crate::queries::sentinel::replace_explanations(connection, &mixed_explanations)
                    .await?;
                let updated_even =
                    crate::queries::sentinel::explanation_of(connection, &fingerprints[0])
                        .await?
                        .unwrap();
                assert_eq!(updated_even.explanation_json, serde_json::json!({ "updated": 0 }));
                assert!(
                    crate::queries::sentinel::explanation_of(connection, &fingerprints[1])
                        .await?
                        .is_none()
                );

                let suggested_actions: Vec<_> = fingerprints
                    .iter()
                    .enumerate()
                    .map(|(index, fp)| crate::queries::sentinel::NewSentinelAction {
                        fingerprint: fp.clone(),
                        kind: crate::types::sentinel::SentinelActionKind::Open,
                        status: if index == 0 {
                            crate::types::sentinel::SentinelActionStatus::Enqueued
                        } else {
                            crate::types::sentinel::SentinelActionStatus::Suggested
                        },
                        reason: None,
                        issue: None,
                        payload_json: Some(serde_json::json!({ "initial": index })),
                        grade: None,
                        explained: false,
                        created_at: now,
                        completed_at: None,
                    })
                    .collect();
                let inserted_actions =
                    crate::queries::sentinel::insert_actions(connection, &suggested_actions)
                        .await?;
                let refresh_batch: Vec<_> = inserted_actions
                    .iter()
                    .enumerate()
                    .map(|(index, action)| crate::queries::sentinel::RefreshSuggestion {
                        id: action.id,
                        payload_json: serde_json::json!({ "refreshed": index }),
                        issue: (index % 2 == 1)
                            .then(|| issue_ref(i64::try_from(index + 1).unwrap())),
                    })
                    .collect();
                let refreshed =
                    crate::queries::sentinel::refresh_suggestions(connection, &refresh_batch)
                        .await?;
                assert_eq!(refreshed.len(), count - 1);
                let refreshed_by_id: std::collections::BTreeMap<_, _> =
                    refreshed.into_iter().map(|row| (row.id, row)).collect();
                assert!(!refreshed_by_id.contains_key(&inserted_actions[0].id));
                let second = refreshed_by_id.get(&inserted_actions[1].id).unwrap();
                assert_eq!(second.payload_json, Some(serde_json::json!({ "refreshed": 1 })));
                assert_eq!(second.issue_number, Some(issue_ref(2).number));
                let third = refreshed_by_id.get(&inserted_actions[2].id).unwrap();
                assert_eq!(third.payload_json, Some(serde_json::json!({ "refreshed": 2 })));
                assert_eq!(third.issue_number, None);

                Ok(())
            }),
        ))
        .await
        .unwrap();
    }
}
