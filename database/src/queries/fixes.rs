use crate::Run as _;
use diesel::PgExpressionMethods as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const READINGS_PER_STAGE_MAX: usize = 32;
pub const ROUNDS_MAX: i16 = 20;
pub const EVENTS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(200).unwrap();
pub const WATCHES_PER_ITEM_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(20).unwrap();
pub(crate) const LATEST_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(5_000).unwrap();
const READINGS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(4_000).unwrap();

const _: () = assert!(ROUNDS_MAX == 20 && READINGS_PER_STAGE_MAX * (1 + 20 * 6) <= 4_000);

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::fix_watches)]
struct WatchRow {
    id: crate::types::FixWatchId,
    public_id: crate::types::Uuidv7,
    finding_fingerprint: Option<crate::types::sentinel::SentinelFingerprint>,
    insight_id: Option<crate::types::InsightId>,
    suggestion_id: Option<crate::types::SuggestionId>,
    solution: Option<crate::types::NonEmptyText>,
    plan_json: serde_json::Value,
    started_at: time::OffsetDateTime,
    admin_user_id: Option<crate::types::AdminUserId>,
    state: crate::types::fixes::FixWatchState,
    next_look_at: time::OffsetDateTime,
    asked_at: Option<time::OffsetDateTime>,
    stuck_reason: Option<crate::types::NonEmptyText>,
    pull_request_number: Option<crate::types::PositiveInteger>,
    merge_commit: Option<crate::types::Commit>,
    merged_at: Option<time::OffsetDateTime>,
    round: crate::types::NonNegativeSmallint,
    deployed_at: Option<time::OffsetDateTime>,
    deployed_version: Option<crate::types::fixes::RunningVersion>,
    verdict: Option<crate::types::fixes::FixVerdict>,
    verdict_reason: Option<crate::types::NonEmptyText>,
    judged_at: Option<time::OffsetDateTime>,
    overruled_verdict: Option<crate::types::fixes::FixVerdict>,
    overruled_at: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merge {
    pub pull_request: crate::types::PositiveInteger,
    pub commit: Option<crate::types::Commit>,
    pub at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployed {
    pub at: time::OffsetDateTime,
    pub version: Option<crate::types::fixes::RunningVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    pub verdict: crate::types::fixes::FixVerdict,
    pub reason: crate::types::NonEmptyText,
    pub at: time::OffsetDateTime,
    pub overruled: Option<Overruled>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overruled {
    pub verdict: crate::types::fixes::FixVerdict,
    pub at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Waiting { stuck: Option<crate::types::NonEmptyText> },
    Watching(Deployed),
    Judged { deployed: Option<Deployed>, judged: Judged },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Watch {
    pub id: crate::types::FixWatchId,
    pub public_id: crate::types::Uuidv7,
    pub item: crate::queries::inbox::Item,
    pub solution: Option<crate::types::NonEmptyText>,
    pub plan: serde_json::Value,
    pub started_at: time::OffsetDateTime,
    pub admin: Option<crate::types::AdminUserId>,
    pub next_look_at: time::OffsetDateTime,
    pub asked_at: Option<time::OffsetDateTime>,
    pub merge: Option<Merge>,
    pub round: crate::types::NonNegativeSmallint,
    pub phase: Phase,
}

impl Watch {
    fn from_row(row: WatchRow) -> Self {
        let deployed =
            row.deployed_at.map(|at| Deployed { at, version: row.deployed_version.clone() });
        let phase = match (row.state, row.verdict, row.verdict_reason, row.judged_at) {
            (crate::types::fixes::FixWatchState::Waiting, None, None, None) => {
                Phase::Waiting { stuck: row.stuck_reason }
            },
            (crate::types::fixes::FixWatchState::Watching, None, None, None) => {
                let deployed =
                    deployed.unwrap_or_else(|| unreachable!("fix_watches_state_machine"));
                Phase::Watching(deployed)
            },
            (crate::types::fixes::FixWatchState::Judged, Some(verdict), Some(reason), Some(at)) => {
                let overruled = row
                    .overruled_verdict
                    .zip(row.overruled_at)
                    .map(|(verdict, at)| Overruled { verdict, at });
                Phase::Judged { deployed, judged: Judged { verdict, reason, at, overruled } }
            },
            _ => unreachable!("fix_watches_judged_has_verdict"),
        };
        let merge = row.pull_request_number.zip(row.merged_at).map(|(pull_request, at)| Merge {
            pull_request,
            commit: row.merge_commit,
            at,
        });
        Self {
            id: row.id,
            public_id: row.public_id,
            item: crate::queries::inbox::Item::from_columns(
                row.finding_fingerprint,
                row.insight_id,
                row.suggestion_id,
            ),
            solution: row.solution,
            plan: row.plan_json,
            started_at: row.started_at,
            admin: row.admin_user_id,
            next_look_at: row.next_look_at,
            asked_at: row.asked_at,
            merge,
            round: row.round,
            phase,
        }
    }

    #[must_use]
    pub const fn verdict(&self) -> Option<crate::types::fixes::FixVerdict> {
        match &self.phase {
            Phase::Judged { judged, .. } => match judged.overruled {
                Some(overruled) => Some(overruled.verdict),
                None => Some(judged.verdict),
            },
            Phase::Waiting { .. } | Phase::Watching(_) => None,
        }
    }

    #[must_use]
    pub const fn deployed(&self) -> Option<&Deployed> {
        match &self.phase {
            Phase::Watching(deployed) => Some(deployed),
            Phase::Judged { deployed, .. } => deployed.as_ref(),
            Phase::Waiting { .. } => None,
        }
    }

    #[must_use]
    pub fn next_round(&self) -> crate::types::NonNegativeSmallint {
        after(self.round)
    }

    #[must_use]
    pub const fn is_open(&self) -> bool {
        !matches!(self.phase, Phase::Judged { .. })
    }
}

fn after(round: crate::types::NonNegativeSmallint) -> crate::types::NonNegativeSmallint {
    crate::types::NonNegativeSmallint::try_from(round.saturating_add(1))
        .unwrap_or_else(|_| unreachable!("a round only grows"))
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewWatch {
    pub item: crate::queries::inbox::Item,
    pub solution: Option<crate::types::NonEmptyText>,
    pub plan: serde_json::Value,
    pub admin: Option<crate::types::AdminUserId>,
}

pub async fn open(
    connection: &mut crate::WriteConnection<'_>,
    new: &NewWatch,
) -> Result<Option<crate::types::FixWatchId>, crate::Error> {
    let now = connection.now();
    let (fingerprint, insight, suggestion) = new.item.columns();
    let first = crate::types::NonNegativeSmallint::try_from(0)
        .unwrap_or_else(|_| unreachable!("zero is not negative"));
    diesel::insert_into(crate::schema::fix_watches::table)
        .values((
            crate::schema::fix_watches::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::fix_watches::finding_fingerprint.eq(fingerprint),
            crate::schema::fix_watches::insight_id.eq(insight),
            crate::schema::fix_watches::suggestion_id.eq(suggestion),
            crate::schema::fix_watches::solution.eq(new.solution.as_ref()),
            crate::schema::fix_watches::plan_json.eq(&new.plan),
            crate::schema::fix_watches::started_at.eq(now),
            crate::schema::fix_watches::admin_user_id.eq(new.admin),
            crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Waiting),
            crate::schema::fix_watches::next_look_at.eq(now),
            crate::schema::fix_watches::round.eq(first),
        ))
        .on_conflict_do_nothing()
        .returning(crate::schema::fix_watches::id)
        .get_at_most_one(connection)
        .await
}

pub async fn due(
    connection: &mut crate::ReadConnection<'_>,
    now: time::OffsetDateTime,
    limit: std::num::NonZeroU16,
) -> Result<Vec<crate::types::FixWatchId>, crate::Error> {
    crate::schema::fix_watches::table
        .filter(crate::schema::fix_watches::state.ne(crate::types::fixes::FixWatchState::Judged))
        .filter(crate::schema::fix_watches::next_look_at.le(now))
        .order((
            crate::schema::fix_watches::next_look_at.asc(),
            crate::schema::fix_watches::id.asc(),
        ))
        .select(crate::schema::fix_watches::id)
        .load_up_to(connection, limit)
        .await
}

pub async fn watch(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::FixWatchId,
) -> Result<Option<Watch>, crate::Error> {
    let row = crate::schema::fix_watches::table
        .filter(crate::schema::fix_watches::id.eq(id))
        .select(WatchRow::as_select())
        .load_at_most_one(connection)
        .await?;
    Ok(row.map(Watch::from_row))
}

pub async fn watches_of(
    connection: &mut crate::ReadConnection<'_>,
    item: &crate::queries::inbox::Item,
) -> Result<Vec<Watch>, crate::Error> {
    let watches = crate::schema::fix_watches::table
        .select(WatchRow::as_select())
        .order(crate::schema::fix_watches::id.desc());
    let rows = match item {
        crate::queries::inbox::Item::Finding(fingerprint) => {
            watches
                .filter(crate::schema::fix_watches::finding_fingerprint.eq(fingerprint))
                .load_up_to(connection, WATCHES_PER_ITEM_MAX)
                .await?
        },
        crate::queries::inbox::Item::Insight(id) => {
            watches
                .filter(crate::schema::fix_watches::insight_id.eq(id))
                .load_up_to(connection, WATCHES_PER_ITEM_MAX)
                .await?
        },
        crate::queries::inbox::Item::Suggestion(id) => {
            watches
                .filter(crate::schema::fix_watches::suggestion_id.eq(id))
                .load_up_to(connection, WATCHES_PER_ITEM_MAX)
                .await?
        },
    };
    Ok(rows.into_iter().map(Watch::from_row).collect())
}

pub async fn latest(
    connection: &mut crate::ReadConnection<'_>,
    kind: crate::queries::inbox::Kind,
) -> Result<Vec<Watch>, crate::Error> {
    let watches = crate::schema::fix_watches::table.select(WatchRow::as_select());
    let newest = crate::schema::fix_watches::id.desc();
    let rows = match kind {
        crate::queries::inbox::Kind::Finding => {
            watches
                .filter(crate::schema::fix_watches::finding_fingerprint.is_not_null())
                .distinct_on(crate::schema::fix_watches::finding_fingerprint)
                .order((crate::schema::fix_watches::finding_fingerprint.asc(), newest))
                .load_up_to(connection, LATEST_MAX)
                .await?
        },
        crate::queries::inbox::Kind::Insight => {
            watches
                .filter(crate::schema::fix_watches::insight_id.is_not_null())
                .distinct_on(crate::schema::fix_watches::insight_id)
                .order((crate::schema::fix_watches::insight_id.asc(), newest))
                .load_up_to(connection, LATEST_MAX)
                .await?
        },
        crate::queries::inbox::Kind::Suggestion => {
            watches
                .filter(crate::schema::fix_watches::suggestion_id.is_not_null())
                .distinct_on(crate::schema::fix_watches::suggestion_id)
                .order((crate::schema::fix_watches::suggestion_id.asc(), newest))
                .load_up_to(connection, LATEST_MAX)
                .await?
        },
    };
    Ok(rows.into_iter().map(Watch::from_row).collect())
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::fix_readings)]
pub struct Reading {
    pub round: crate::types::NonNegativeSmallint,
    pub stage: crate::types::fixes::FixStage,
    pub position: crate::types::NonNegativeSmallint,
    pub outcome: crate::types::fixes::FixReadOutcome,
    pub value: Option<f64>,
    pub note: Option<crate::types::NonEmptyText>,
    pub read_at: time::OffsetDateTime,
}

pub async fn readings(
    connection: &mut crate::ReadConnection<'_>,
    watch_id: crate::types::FixWatchId,
) -> Result<Vec<Reading>, crate::Error> {
    crate::schema::fix_readings::table
        .filter(crate::schema::fix_readings::watch_id.eq(watch_id))
        .order((
            crate::schema::fix_readings::round.desc(),
            crate::schema::fix_readings::stage.asc(),
            crate::schema::fix_readings::position.asc(),
        ))
        .select(Reading::as_select())
        .load_up_to(connection, READINGS_MAX)
        .await
}

#[derive(Debug, Clone, PartialEq)]
pub enum Read {
    Found(f64),
    Quiet,
    Unreadable(crate::types::NonEmptyText),
}

pub async fn save_readings(
    connection: &mut crate::WriteConnection<'_>,
    watch_id: crate::types::FixWatchId,
    round: crate::types::NonNegativeSmallint,
    stage: crate::types::fixes::FixStage,
    at: time::OffsetDateTime,
    reads: &[Option<Read>],
) -> Result<(), crate::Error> {
    assert!(reads.len() <= READINGS_PER_STAGE_MAX, "{} readings", reads.len());
    assert_eq!(stage == crate::types::fixes::FixStage::Before, *round == 0);
    if matches!(
        stage,
        crate::types::fixes::FixStage::Waiting
            | crate::types::fixes::FixStage::Asked
            | crate::types::fixes::FixStage::Last
    ) {
        diesel::delete(
            crate::schema::fix_readings::table
                .filter(crate::schema::fix_readings::watch_id.eq(watch_id))
                .filter(crate::schema::fix_readings::round.eq(round))
                .filter(crate::schema::fix_readings::stage.eq(stage)),
        )
        .execute_at_most(connection, READINGS_PER_STAGE_MAX)
        .await?;
    }
    let rows: Vec<_> = reads
        .iter()
        .zip(0_i16..)
        .filter_map(|(read, position)| Some((read.as_ref()?, position)))
        .map(|(read, position)| {
            let position = crate::types::NonNegativeSmallint::try_from(position)
                .unwrap_or_else(|_| unreachable!("a position starts at zero"));
            let (outcome, value, note) = match read {
                Read::Found(value) => {
                    assert!(value.is_finite(), "a finite reading");
                    (crate::types::fixes::FixReadOutcome::Found, Some(*value), None)
                },
                Read::Quiet => (crate::types::fixes::FixReadOutcome::Quiet, None, None),
                Read::Unreadable(why) => {
                    (crate::types::fixes::FixReadOutcome::Unreadable, None, Some(why))
                },
            };
            (
                crate::schema::fix_readings::watch_id.eq(watch_id),
                crate::schema::fix_readings::round.eq(round),
                crate::schema::fix_readings::stage.eq(stage),
                crate::schema::fix_readings::position.eq(position),
                crate::schema::fix_readings::outcome.eq(outcome),
                crate::schema::fix_readings::value.eq(value),
                crate::schema::fix_readings::note.eq(note),
                crate::schema::fix_readings::read_at.eq(at),
            )
        })
        .collect();
    if rows.is_empty() {
        return Ok(());
    }
    diesel::insert_into(crate::schema::fix_readings::table)
        .values(rows)
        .on_conflict_do_nothing()
        .execute_at_most(connection, reads.len())
        .await?;
    Ok(())
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::fix_events)]
pub struct Event {
    pub kind: crate::types::fixes::FixEventKind,
    pub at: time::OffsetDateTime,
    pub note: Option<crate::types::NonEmptyText>,
    pub version: Option<crate::types::fixes::RunningVersion>,
    pub verdict: Option<crate::types::fixes::FixVerdict>,
    pub admin_user_id: Option<crate::types::AdminUserId>,
}

pub async fn events(
    connection: &mut crate::ReadConnection<'_>,
    watch_id: crate::types::FixWatchId,
) -> Result<Vec<Event>, crate::Error> {
    crate::schema::fix_events::table
        .filter(crate::schema::fix_events::watch_id.eq(watch_id))
        .order(crate::schema::fix_events::id.desc())
        .select(Event::as_select())
        .load_up_to(connection, EVENTS_MAX)
        .await
}

pub async fn insert_event(
    connection: &mut crate::WriteConnection<'_>,
    watch_id: crate::types::FixWatchId,
    event: &Event,
) -> Result<(), crate::Error> {
    diesel::insert_into(crate::schema::fix_events::table)
        .values((
            crate::schema::fix_events::watch_id.eq(watch_id),
            crate::schema::fix_events::kind.eq(event.kind),
            crate::schema::fix_events::at.eq(event.at),
            crate::schema::fix_events::note.eq(event.note.as_ref()),
            crate::schema::fix_events::version.eq(event.version.as_ref()),
            crate::schema::fix_events::verdict.eq(event.verdict),
            crate::schema::fix_events::admin_user_id.eq(event.admin_user_id),
        ))
        .execute_one(connection)
        .await
}

pub async fn look_again_at(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
    asked_at: Option<time::OffsetDateTime>,
    next_look_at: time::OffsetDateTime,
) -> Result<bool, crate::Error> {
    diesel::update(
        crate::schema::fix_watches::table
            .filter(crate::schema::fix_watches::id.eq(id))
            .filter(crate::schema::fix_watches::asked_at.is_not_distinct_from(asked_at))
            .filter(
                crate::schema::fix_watches::state.ne(crate::types::fixes::FixWatchState::Judged),
            ),
    )
    .set((
        crate::schema::fix_watches::next_look_at.eq(next_look_at),
        crate::schema::fix_watches::asked_at.eq(None::<time::OffsetDateTime>),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn postpone(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
    next_look_at: time::OffsetDateTime,
) -> Result<bool, crate::Error> {
    diesel::update(
        crate::schema::fix_watches::table.filter(crate::schema::fix_watches::id.eq(id)).filter(
            crate::schema::fix_watches::state.ne(crate::types::fixes::FixWatchState::Judged),
        ),
    )
    .set(crate::schema::fix_watches::next_look_at.eq(next_look_at))
    .execute_at_most_one(connection)
    .await
}

pub async fn ask(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
) -> Result<bool, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::fix_watches::table.filter(crate::schema::fix_watches::id.eq(id)).filter(
            crate::schema::fix_watches::state.ne(crate::types::fixes::FixWatchState::Judged),
        ),
    )
    .set((
        crate::schema::fix_watches::asked_at.eq(now),
        crate::schema::fix_watches::next_look_at.eq(now),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn merged(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
    merge: &Merge,
) -> Result<bool, crate::Error> {
    diesel::update(
        crate::schema::fix_watches::table.filter(crate::schema::fix_watches::id.eq(id)).filter(
            crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Waiting),
        ),
    )
    .set((
        crate::schema::fix_watches::pull_request_number.eq(merge.pull_request),
        crate::schema::fix_watches::merge_commit.eq(merge.commit.as_ref()),
        crate::schema::fix_watches::merged_at.eq(merge.at),
        crate::schema::fix_watches::stuck_reason.eq(None::<crate::types::NonEmptyText>),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn stuck(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
    reason: Option<&crate::types::NonEmptyText>,
) -> Result<bool, crate::Error> {
    diesel::update(
        crate::schema::fix_watches::table
            .filter(crate::schema::fix_watches::id.eq(id))
            .filter(
                crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Waiting),
            )
            .filter(crate::schema::fix_watches::stuck_reason.is_distinct_from(reason)),
    )
    .set(crate::schema::fix_watches::stuck_reason.eq(reason))
    .execute_at_most_one(connection)
    .await
}

pub async fn deployed(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
    round_before: crate::types::NonNegativeSmallint,
    deployed: &Deployed,
) -> Result<bool, crate::Error> {
    let round = after(round_before);
    diesel::update(
        crate::schema::fix_watches::table
            .filter(crate::schema::fix_watches::id.eq(id))
            .filter(crate::schema::fix_watches::round.eq(round_before))
            .filter(
                crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Waiting),
            ),
    )
    .set((
        crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Watching),
        crate::schema::fix_watches::round.eq(round),
        crate::schema::fix_watches::deployed_at.eq(deployed.at),
        crate::schema::fix_watches::deployed_version.eq(deployed.version.as_ref()),
        crate::schema::fix_watches::stuck_reason.eq(None::<crate::types::NonEmptyText>),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn runs_now(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
    version: &crate::types::fixes::RunningVersion,
) -> Result<bool, crate::Error> {
    diesel::update(
        crate::schema::fix_watches::table
            .filter(crate::schema::fix_watches::id.eq(id))
            .filter(
                crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Watching),
            )
            .filter(crate::schema::fix_watches::deployed_version.is_distinct_from(version)),
    )
    .set(crate::schema::fix_watches::deployed_version.eq(version))
    .execute_at_most_one(connection)
    .await
}

pub async fn rolled_back(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
    reason: &crate::types::NonEmptyText,
) -> Result<bool, crate::Error> {
    diesel::update(
        crate::schema::fix_watches::table.filter(crate::schema::fix_watches::id.eq(id)).filter(
            crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Watching),
        ),
    )
    .set((
        crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Waiting),
        crate::schema::fix_watches::deployed_at.eq(None::<time::OffsetDateTime>),
        crate::schema::fix_watches::deployed_version
            .eq(None::<crate::types::fixes::RunningVersion>),
        crate::schema::fix_watches::stuck_reason.eq(reason),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn judge(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
    verdict: crate::types::fixes::FixVerdict,
    reason: &crate::types::NonEmptyText,
) -> Result<bool, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::fix_watches::table.filter(crate::schema::fix_watches::id.eq(id)).filter(
            crate::schema::fix_watches::state.ne(crate::types::fixes::FixWatchState::Judged),
        ),
    )
    .set((
        crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Judged),
        crate::schema::fix_watches::asked_at.eq(None::<time::OffsetDateTime>),
        crate::schema::fix_watches::stuck_reason.eq(None::<crate::types::NonEmptyText>),
        crate::schema::fix_watches::verdict.eq(verdict),
        crate::schema::fix_watches::verdict_reason.eq(reason),
        crate::schema::fix_watches::judged_at.eq(now),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn overrule(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::FixWatchId,
    verdict: crate::types::fixes::FixVerdict,
) -> Result<bool, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::fix_watches::table.filter(crate::schema::fix_watches::id.eq(id)).filter(
            crate::schema::fix_watches::state.eq(crate::types::fixes::FixWatchState::Judged),
        ),
    )
    .set((
        crate::schema::fix_watches::overruled_verdict.eq(verdict),
        crate::schema::fix_watches::overruled_at.eq(now),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn count_finished_runs(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    since: time::OffsetDateTime,
    until: time::OffsetDateTime,
) -> Result<u32, crate::Error> {
    let count: i64 = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(
            crate::schema::runs::state
                .eq_any([crate::types::RunState::Succeeded, crate::types::RunState::Failed]),
        )
        .filter(crate::schema::runs::created_at.ge(since))
        .filter(crate::schema::runs::created_at.lt(until))
        .count()
        .load_one(connection)
        .await?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}
