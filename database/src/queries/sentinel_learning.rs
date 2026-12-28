use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pub const RAISES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(5_000).unwrap();
pub const OUTCOMES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(5_000).unwrap();
pub const CHANGES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(512).unwrap();
pub const RUNS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::MAX;
pub const FAILED_TESTS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::MAX;
pub const DAILY_SIGHTINGS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(20_000).unwrap();
pub const FLAKY_REPOS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(1_024).unwrap();
pub const FLAKES_LEFT_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(5_000).unwrap();
pub const PRUNED_AT_ONCE_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(512).unwrap();

const _: () = assert!(
    crate::queries::projects::LIST_LIMIT_MAX
        <= crate::queries::performance::BATCH_WINDOW_PROJECTS_MAX
);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_actions)]
pub struct Step {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub kind: crate::types::sentinel::SentinelActionKind,
    pub status: crate::types::sentinel::SentinelActionStatus,
    pub created_at: time::OffsetDateTime,
    pub completed_at: Option<time::OffsetDateTime>,
}

pub async fn steps_since_or_waiting(
    connection: &mut crate::ReadConnection<'_>,
    since: time::OffsetDateTime,
) -> Result<Vec<Step>, crate::Error> {
    let kinds = [
        crate::types::sentinel::SentinelActionKind::Open,
        crate::types::sentinel::SentinelActionKind::Reopen,
        crate::types::sentinel::SentinelActionKind::FileIssue,
        crate::types::sentinel::SentinelActionKind::Mute,
    ];
    crate::schema::sentinel_actions::table
        .filter(crate::schema::sentinel_actions::kind.eq_any(kinds))
        .filter(
            crate::schema::sentinel_actions::created_at
                .ge(since)
                .or(crate::schema::sentinel_actions::status
                    .eq(crate::types::sentinel::SentinelActionStatus::Suggested)),
        )
        .order((
            crate::schema::sentinel_actions::created_at.desc(),
            crate::schema::sentinel_actions::id.desc(),
        ))
        .select(Step::as_select())
        .load_up_to(connection, RAISES_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_outcomes)]
pub struct Outcome {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub outcome: crate::types::sentinel::SentinelOutcome,
    pub happened_at: time::OffsetDateTime,
}

pub async fn outcomes_since(
    connection: &mut crate::ReadConnection<'_>,
    since: time::OffsetDateTime,
) -> Result<Vec<Outcome>, crate::Error> {
    crate::schema::sentinel_outcomes::table
        .filter(crate::schema::sentinel_outcomes::happened_at.ge(since))
        .order((
            crate::schema::sentinel_outcomes::happened_at.desc(),
            crate::schema::sentinel_outcomes::id.desc(),
        ))
        .select(Outcome::as_select())
        .load_up_to(connection, OUTCOMES_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_daily_sightings)]
pub struct DailySightings {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub day: time::Date,
    pub sightings: crate::types::PositiveInteger,
}

pub async fn daily_sightings(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
    since: time::Date,
) -> Result<Vec<DailySightings>, crate::Error> {
    crate::schema::sentinel_daily_sightings::table
        .filter(crate::schema::sentinel_daily_sightings::fingerprint.eq_any(fingerprints))
        .filter(crate::schema::sentinel_daily_sightings::day.ge(since))
        .order((
            crate::schema::sentinel_daily_sightings::day.desc(),
            crate::schema::sentinel_daily_sightings::fingerprint.asc(),
        ))
        .select(DailySightings::as_select())
        .load_up_to(connection, DAILY_SIGHTINGS_MAX)
        .await
}

pub async fn prune_daily_sightings(
    connection: &mut crate::WriteConnection<'_>,
    before: time::Date,
) -> Result<usize, crate::Error> {
    let old: Vec<DailySightings> = crate::schema::sentinel_daily_sightings::table
        .filter(crate::schema::sentinel_daily_sightings::day.lt(before))
        .order((
            crate::schema::sentinel_daily_sightings::day.asc(),
            crate::schema::sentinel_daily_sightings::fingerprint.asc(),
        ))
        .select(DailySightings::as_select())
        .load_up_to(connection, PRUNED_AT_ONCE_MAX)
        .await?;
    let Some(oldest) = old.first().map(|row| row.day) else {
        return Ok(0);
    };
    let of_that_day: Vec<_> =
        old.into_iter().filter(|row| row.day == oldest).map(|row| row.fingerprint).collect();
    diesel::delete(
        crate::schema::sentinel_daily_sightings::table.filter(
            crate::schema::sentinel_daily_sightings::day
                .eq(oldest)
                .and(crate::schema::sentinel_daily_sightings::fingerprint.eq_any(&of_that_day)),
        ),
    )
    .execute_at_most(connection, of_that_day.len())
    .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_changes)]
pub struct Change {
    pub id: crate::types::SentinelChangeId,
    pub key: crate::types::NonEmptyText,
    pub proposal_json: serde_json::Value,
    pub status: crate::types::sentinel::SentinelChangeStatus,
    pub suggested_at: time::OffsetDateTime,
    pub decided_at: Option<time::OffsetDateTime>,
    pub reverted_at: Option<time::OffsetDateTime>,
}

pub async fn list_changes(
    connection: &mut crate::ReadConnection<'_>,
    statuses: &[crate::types::sentinel::SentinelChangeStatus],
) -> Result<Vec<Change>, crate::Error> {
    crate::schema::sentinel_changes::table
        .filter(crate::schema::sentinel_changes::status.eq_any(statuses))
        .order((
            crate::schema::sentinel_changes::suggested_at.desc(),
            crate::schema::sentinel_changes::id.desc(),
        ))
        .select(Change::as_select())
        .load_up_to(connection, CHANGES_MAX)
        .await
}

pub async fn change_for_update(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SentinelChangeId,
) -> Result<Option<Change>, crate::Error> {
    crate::schema::sentinel_changes::table
        .filter(crate::schema::sentinel_changes::id.eq(id))
        .select(Change::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await
}

pub async fn suggest_change(
    connection: &mut crate::WriteConnection<'_>,
    key: &crate::types::NonEmptyText,
    proposal_json: &serde_json::Value,
) -> Result<Change, crate::Error> {
    let now = connection.now().get();
    diesel::insert_into(crate::schema::sentinel_changes::table)
        .values((
            crate::schema::sentinel_changes::key.eq(key),
            crate::schema::sentinel_changes::proposal_json.eq(proposal_json),
            crate::schema::sentinel_changes::status
                .eq(crate::types::sentinel::SentinelChangeStatus::Suggested),
            crate::schema::sentinel_changes::suggested_at.eq(now),
        ))
        .returning(Change::as_returning())
        .get_one(connection)
        .await
}

pub async fn refresh_change(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SentinelChangeId,
    proposal_json: &serde_json::Value,
) -> Result<Change, crate::Error> {
    let suggested = crate::types::sentinel::SentinelChangeStatus::Suggested;
    diesel::update(crate::schema::sentinel_changes::table.find(id))
        .filter(crate::schema::sentinel_changes::status.eq(suggested))
        .set(crate::schema::sentinel_changes::proposal_json.eq(proposal_json))
        .returning(Change::as_returning())
        .get_one(connection)
        .await
}

pub async fn end_suggested_change(
    connection: &mut crate::WriteConnection<'_>,
    change: &Change,
    status: crate::types::sentinel::SentinelChangeStatus,
) -> Result<Change, crate::Error> {
    assert_eq!(change.status, crate::types::sentinel::SentinelChangeStatus::Suggested);
    let decided_at = connection.now().get().max(change.suggested_at);
    diesel::update(crate::schema::sentinel_changes::table.find(change.id))
        .filter(crate::schema::sentinel_changes::status.eq(change.status))
        .set((
            crate::schema::sentinel_changes::status.eq(status),
            crate::schema::sentinel_changes::decided_at.eq(Some(decided_at)),
        ))
        .returning(Change::as_returning())
        .get_one(connection)
        .await
}

pub async fn revert_change(
    connection: &mut crate::WriteConnection<'_>,
    change: &Change,
) -> Result<Change, crate::Error> {
    assert_eq!(change.status, crate::types::sentinel::SentinelChangeStatus::Accepted);
    let reverted_at = change.decided_at.map(|at| connection.now().get().max(at));
    diesel::update(crate::schema::sentinel_changes::table.find(change.id))
        .filter(crate::schema::sentinel_changes::status.eq(change.status))
        .set((
            crate::schema::sentinel_changes::status
                .eq(crate::types::sentinel::SentinelChangeStatus::Reverted),
            crate::schema::sentinel_changes::reverted_at.eq(reverted_at),
        ))
        .returning(Change::as_returning())
        .get_one(connection)
        .await
}

pub async fn end_snooze(
    connection: &mut crate::WriteConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    until: time::OffsetDateTime,
) -> Result<bool, crate::Error> {
    let nobody: Option<time::OffsetDateTime> = None;
    diesel::update(
        crate::schema::sentinel_findings::table.filter(
            crate::schema::sentinel_findings::fingerprint
                .eq(fingerprint)
                .and(crate::schema::sentinel_findings::snoozed_until.eq(Some(until))),
        ),
    )
    .set((
        crate::schema::sentinel_findings::snoozed_until.eq(nobody),
        crate::schema::sentinel_findings::updated_at.eq(connection.now().get()),
    ))
    .execute_at_most_one(connection)
    .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_findings)]
pub struct FlakeLeft {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub evidence_json: serde_json::Value,
    pub last_seen: time::OffsetDateTime,
}

pub async fn flakes_left_since(
    connection: &mut crate::ReadConnection<'_>,
    since: time::OffsetDateTime,
) -> Result<Vec<FlakeLeft>, crate::Error> {
    let flaky = crate::types::sentinel::SentinelProbeKind::Flaky;
    let zero = crate::types::NonNegativeInteger::try_from(0)
        .unwrap_or_else(|_| unreachable!("0 is non-negative"));
    crate::schema::sentinel_findings::table
        .filter(crate::schema::sentinel_findings::kind.eq(flaky))
        .filter(crate::schema::sentinel_findings::absent_sweeps.gt(zero))
        .filter(crate::schema::sentinel_findings::last_seen.ge(since))
        .order((
            crate::schema::sentinel_findings::last_seen.desc(),
            crate::schema::sentinel_findings::fingerprint.asc(),
        ))
        .select(FlakeLeft::as_select())
        .load_up_to(connection, FLAKES_LEFT_MAX)
        .await
}

pub async fn flaky_issue_repos(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<crate::types::sentinel::SentinelRepo>, crate::Error> {
    let flaky = crate::types::sentinel::SentinelProbeKind::Flaky;
    crate::schema::sentinel_findings::table
        .filter(crate::schema::sentinel_findings::kind.eq(flaky))
        .filter(crate::schema::sentinel_findings::issue_repo.is_not_null())
        .select(crate::schema::sentinel_findings::issue_repo.assume_not_null())
        .distinct()
        .order(crate::schema::sentinel_findings::issue_repo.assume_not_null().asc())
        .load_up_to(connection, FLAKY_REPOS_MAX)
        .await
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::sentinel_control)]
struct ScorecardRow {
    scorecard_json: Option<serde_json::Value>,
}

pub async fn scorecard(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Option<serde_json::Value>, crate::Error> {
    let row = crate::schema::sentinel_control::table
        .select(ScorecardRow::as_select())
        .load_one(connection)
        .await?;
    Ok(row.scorecard_json)
}

pub async fn set_scorecard(
    connection: &mut crate::WriteConnection<'_>,
    scorecard_json: &serde_json::Value,
) -> Result<(), crate::Error> {
    diesel::update(crate::schema::sentinel_control::table)
        .set(crate::schema::sentinel_control::scorecard_json.eq(Some(scorecard_json)))
        .execute_one(connection)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::runs)]
pub struct RunBranch {
    pub id: crate::types::RunId,
    pub public_id: crate::types::Uuidv7,
    pub ref_name: crate::types::GitRefName,
}

pub async fn run_branches(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
    since: time::OffsetDateTime,
) -> Result<Vec<RunBranch>, crate::Error> {
    assert!(
        project_ids.len() <= usize::from(crate::queries::performance::BATCH_WINDOW_PROJECTS_MAX)
    );
    if project_ids.is_empty() {
        return Ok(Vec::new());
    }
    crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq_any(project_ids))
        .filter(crate::schema::runs::created_at.ge(since))
        .order((crate::schema::runs::created_at.desc(), crate::schema::runs::id.desc()))
        .select(RunBranch::as_select())
        .load_up_to(connection, RUNS_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_failed_tests)]
pub struct FailedTests {
    pub job_id: crate::types::JobId,
    pub attempt: crate::types::NonNegativeSmallint,
    pub tests_json: serde_json::Value,
}

pub async fn failed_tests(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
    kinds: crate::types::JobKinds,
    since: time::OffsetDateTime,
) -> Result<Vec<FailedTests>, crate::Error> {
    assert!(
        project_ids.len() <= usize::from(crate::queries::performance::BATCH_WINDOW_PROJECTS_MAX)
    );
    if project_ids.is_empty() {
        return Ok(Vec::new());
    }
    crate::schema::job_failed_tests::table
        .inner_join(
            crate::schema::jobs::table
                .on(crate::schema::job_failed_tests::job_id.eq(crate::schema::jobs::id)),
        )
        .inner_join(
            crate::schema::runs::table.on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
        )
        .filter(crate::schema::runs::project_id.eq_any(project_ids))
        .filter(crate::schema::jobs::kind.eq_any(kinds.as_slice()))
        .filter(crate::schema::runs::created_at.ge(since))
        .order((
            crate::schema::job_failed_tests::job_id.desc(),
            crate::schema::job_failed_tests::attempt.desc(),
        ))
        .select(FailedTests::as_select())
        .load_up_to(connection, FAILED_TESTS_MAX)
        .await
}

pub async fn record_failed_tests(
    connection: &mut crate::WriteConnection<'_>,
    rows: &[FailedTests],
) -> Result<usize, crate::Error> {
    if rows.is_empty() {
        return Ok(0);
    }
    let values: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                crate::schema::job_failed_tests::job_id.eq(row.job_id),
                crate::schema::job_failed_tests::attempt.eq(row.attempt),
                crate::schema::job_failed_tests::tests_json.eq(&row.tests_json),
            )
        })
        .collect();
    diesel::insert_into(crate::schema::job_failed_tests::table)
        .values(values)
        .on_conflict_do_nothing()
        .execute_at_most(connection, rows.len())
        .await
}
