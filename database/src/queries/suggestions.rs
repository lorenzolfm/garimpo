use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pub const OPTIONS_MIN: usize = 2;
pub const OPTIONS_MAX: u16 = 3;
pub const EVIDENCE_PER_SUGGESTION_MAX: u16 = 8;
pub const NEW_PER_LOOP_MAX: u32 = 20;
pub const TITLES_COMPARED_MAX: u16 = 500;
pub const LISTED_MAX: u16 = 200;
pub const TRACKED_AT_ONCE_MAX: u16 = 50;
pub const HANDOFF_LASTS: time::Duration = time::Duration::minutes(5);
const EVENTS_LISTED_MAX: u16 = 100;

const fn nonzero(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(value) => value,
        None => unreachable!(),
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::suggestions)]
pub struct Suggestion {
    pub id: crate::types::SuggestionId,
    pub public_id: crate::types::Uuidv7,
    pub loop_id: crate::types::LoopId,
    pub project_id: crate::types::ProjectId,
    pub analysis_id: crate::types::AnalysisId,
    pub title: crate::types::insights::InsightTitle,
    pub problem: crate::types::analyses::AnalystProse,
    pub impact: crate::types::loops::SuggestionLevel,
    pub recommended_position: crate::types::NonNegativeSmallint,
    pub state: crate::types::loops::SuggestionState,
    pub handoff_until: Option<time::OffsetDateTime>,
    pub chosen_position: Option<crate::types::NonNegativeSmallint>,
    pub comparison_json: serde_json::Value,
    pub issue_number: Option<crate::types::PositiveInteger>,
    pub issue_url: Option<crate::types::loops::GithubIssueUrl>,
    pub pull_request_number: Option<crate::types::PositiveInteger>,
    pub dismiss_reason: Option<crate::types::analyses::AnalystProse>,
    pub outcome: Option<crate::types::loops::SuggestionOutcome>,
    pub outcome_note: Option<crate::types::analyses::AnalystProse>,
    pub created_at: time::OffsetDateTime,
    pub state_changed_at: time::OffsetDateTime,
    pub chosen_version_id: Option<crate::types::DesignVersionId>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
pub struct Listed {
    #[diesel(embed)]
    pub suggestion: Suggestion,
    #[diesel(select_expression = crate::schema::loops::public_id)]
    pub loop_public_id: crate::types::Uuidv7,
    #[diesel(select_expression = crate::schema::loops::name)]
    pub loop_name: crate::types::loops::LoopName,
    #[diesel(select_expression = crate::schema::projects::slug)]
    pub project_slug: crate::types::ProjectSlug,
    #[diesel(select_expression = crate::schema::projects::github_owner)]
    pub github_owner: crate::types::GithubLogin,
    #[diesel(select_expression = crate::schema::projects::github_repo)]
    pub github_repo: crate::types::GithubRepoName,
    #[diesel(select_expression = crate::schema::projects::installation_id)]
    pub installation_id: Option<crate::types::PositiveBigint>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::suggestion_options)]
pub struct SuggestedOption {
    pub title: crate::types::insights::InsightTitle,
    pub summary: crate::types::analyses::AnalystProse,
    pub impact: crate::types::analyses::AnalystProse,
    pub scope: crate::types::analyses::AnalystProse,
    pub risk: crate::types::analyses::AnalystProse,
    pub risk_level: crate::types::loops::SuggestionLevel,
    pub brief: crate::types::loops::LoopText,
    pub impact_level: Option<crate::types::loops::SuggestionLevel>,
    pub scope_level: Option<crate::types::loops::SuggestionLevel>,
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::suggestion_signals)]
pub struct SignalEvidence {
    pub note: crate::types::analyses::AnalystProse,
    pub result_id: crate::types::Uuidv7,
    pub kind: crate::types::observability::ProjectProbeKind,
    pub query: crate::types::mcp::SignalQueryText,
    pub window_start: time::OffsetDateTime,
    pub window_end: time::OffsetDateTime,
    pub measure: crate::types::analyses::EvidenceMeasure,
    pub series: Option<crate::types::analyses::AnalystSeries>,
    pub cited_value: f64,
    pub observed_value: f64,
    pub points_json: serde_json::Value,
    pub goal: Option<crate::types::fixes::MetricGoal>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
pub struct RunEvidence {
    #[diesel(select_expression = crate::schema::suggestion_runs::note)]
    pub note: crate::types::analyses::AnalystProse,
    #[diesel(select_expression = crate::schema::runs::id)]
    pub run_id: crate::types::RunId,
    #[diesel(select_expression = crate::schema::runs::public_id)]
    pub run_public_id: crate::types::Uuidv7,
    #[diesel(select_expression = crate::schema::runs::state)]
    pub state: crate::types::RunState,
    #[diesel(select_expression = crate::schema::runs::ref_name)]
    pub ref_name: crate::types::GitRefName,
    #[diesel(select_expression = crate::schema::runs::head_sha)]
    pub head_sha: crate::types::Commit,
    #[diesel(select_expression = crate::schema::runs::created_at)]
    pub created_at: time::OffsetDateTime,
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
#[diesel(table_name = crate::schema::suggestion_events)]
pub struct Event {
    pub state: crate::types::loops::SuggestionState,
    pub at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Detail {
    pub listed: Listed,
    pub options: Vec<SuggestedOption>,
    pub signals: Vec<SignalEvidence>,
    pub runs: Vec<RunEvidence>,
    pub pages: Vec<crate::queries::tours::PageEvidence>,
    pub events: Vec<Event>,
    pub design: Option<crate::queries::designs::Design>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitedRun {
    pub run_id: crate::types::RunId,
    pub note: crate::types::analyses::AnalystProse,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewSuggestion {
    pub title: crate::types::insights::InsightTitle,
    pub problem: crate::types::analyses::AnalystProse,
    pub impact: crate::types::loops::SuggestionLevel,
    pub options: Vec<SuggestedOption>,
    pub recommended: usize,
    pub signals: Vec<SignalEvidence>,
    pub runs: Vec<CitedRun>,
    pub pages: Vec<crate::queries::tours::CitedPage>,
    pub comparison_json: serde_json::Value,
    pub design: Option<crate::queries::designs::NewDesign>,
}

pub(crate) fn position(index: usize) -> crate::types::NonNegativeSmallint {
    i16::try_from(index)
        .ok()
        .and_then(|index| crate::types::NonNegativeSmallint::try_from(index).ok())
        .unwrap_or_else(|| unreachable!("a suggestion has a few options and citations"))
}

async fn record(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SuggestionId,
    state: crate::types::loops::SuggestionState,
) -> Result<(), crate::Error> {
    let now = connection.now();
    diesel::insert_into(crate::schema::suggestion_events::table)
        .values((
            crate::schema::suggestion_events::suggestion_id.eq(id),
            crate::schema::suggestion_events::state.eq(state),
            crate::schema::suggestion_events::at.eq(now),
        ))
        .execute_one(connection)
        .await
}

pub async fn insert(
    connection: &mut crate::WriteConnection<'_>,
    analysis: &crate::queries::analyses::Analysis,
    new: &NewSuggestion,
) -> Result<(), crate::Error> {
    let loop_id =
        analysis.loop_id.unwrap_or_else(|| unreachable!("only the run of a loop suggests"));
    assert!((OPTIONS_MIN..=usize::from(OPTIONS_MAX)).contains(&new.options.len()));
    assert!(new.recommended < new.options.len());
    assert!(
        !new.signals.is_empty()
            || !new.runs.is_empty()
            || !new.pages.is_empty()
            || new.design.is_some()
    );
    let state = crate::types::loops::SuggestionState::New;
    let now = connection.now();
    let id: crate::types::SuggestionId = diesel::insert_into(crate::schema::suggestions::table)
        .values((
            crate::schema::suggestions::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::suggestions::loop_id.eq(loop_id),
            crate::schema::suggestions::project_id.eq(analysis.project_id),
            crate::schema::suggestions::analysis_id.eq(analysis.id),
            crate::schema::suggestions::title.eq(&new.title),
            crate::schema::suggestions::problem.eq(&new.problem),
            crate::schema::suggestions::impact.eq(new.impact),
            crate::schema::suggestions::recommended_position.eq(position(new.recommended)),
            crate::schema::suggestions::comparison_json.eq(&new.comparison_json),
            crate::schema::suggestions::state.eq(state),
            crate::schema::suggestions::created_at.eq(now),
            crate::schema::suggestions::state_changed_at.eq(now),
        ))
        .returning(crate::schema::suggestions::id)
        .get_one(connection)
        .await?;
    let options: Vec<_> = new
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            (
                crate::schema::suggestion_options::suggestion_id.eq(id),
                crate::schema::suggestion_options::position.eq(position(index)),
                crate::schema::suggestion_options::title.eq(&option.title),
                crate::schema::suggestion_options::summary.eq(&option.summary),
                crate::schema::suggestion_options::impact.eq(&option.impact),
                crate::schema::suggestion_options::scope.eq(&option.scope),
                crate::schema::suggestion_options::risk.eq(&option.risk),
                crate::schema::suggestion_options::risk_level.eq(option.risk_level),
                crate::schema::suggestion_options::brief.eq(&option.brief),
                crate::schema::suggestion_options::impact_level.eq(option.impact_level),
                crate::schema::suggestion_options::scope_level.eq(option.scope_level),
            )
        })
        .collect();
    diesel::insert_into(crate::schema::suggestion_options::table)
        .values(options)
        .execute_exact(connection, new.options.len())
        .await?;
    if !new.signals.is_empty() {
        let rows: Vec<_> = new
            .signals
            .iter()
            .enumerate()
            .map(|(index, cited)| {
                (
                    crate::schema::suggestion_signals::suggestion_id.eq(id),
                    crate::schema::suggestion_signals::position.eq(position(index)),
                    crate::schema::suggestion_signals::note.eq(&cited.note),
                    crate::schema::suggestion_signals::result_id.eq(cited.result_id),
                    crate::schema::suggestion_signals::kind.eq(cited.kind),
                    crate::schema::suggestion_signals::query.eq(&cited.query),
                    crate::schema::suggestion_signals::window_start.eq(cited.window_start),
                    crate::schema::suggestion_signals::window_end.eq(cited.window_end),
                    crate::schema::suggestion_signals::measure.eq(cited.measure),
                    crate::schema::suggestion_signals::series.eq(cited.series.as_ref()),
                    crate::schema::suggestion_signals::cited_value.eq(cited.cited_value),
                    crate::schema::suggestion_signals::observed_value.eq(cited.observed_value),
                    crate::schema::suggestion_signals::points_json.eq(&cited.points_json),
                    crate::schema::suggestion_signals::goal.eq(cited.goal),
                )
            })
            .collect();
        diesel::insert_into(crate::schema::suggestion_signals::table)
            .values(rows)
            .execute_exact(connection, new.signals.len())
            .await?;
    }
    if !new.runs.is_empty() {
        let rows: Vec<_> = new
            .runs
            .iter()
            .enumerate()
            .map(|(index, cited)| {
                (
                    crate::schema::suggestion_runs::suggestion_id.eq(id),
                    crate::schema::suggestion_runs::position.eq(position(index)),
                    crate::schema::suggestion_runs::note.eq(&cited.note),
                    crate::schema::suggestion_runs::run_id.eq(cited.run_id),
                )
            })
            .collect();
        diesel::insert_into(crate::schema::suggestion_runs::table)
            .values(rows)
            .execute_exact(connection, new.runs.len())
            .await?;
    }
    crate::queries::tours::insert(connection, analysis, id, &new.pages).await?;
    if let Some(design) = &new.design {
        assert_eq!(design.versions.len(), new.options.len());
        crate::queries::designs::insert(connection, analysis, id, design).await?;
    }
    record(connection, id, state).await
}

pub async fn titles_of_project(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<crate::types::insights::InsightTitle>, crate::Error> {
    crate::schema::suggestions::table
        .filter(crate::schema::suggestions::project_id.eq(project_id))
        .order(crate::schema::suggestions::id.desc())
        .select(crate::schema::suggestions::title)
        .load_up_to(connection, const { nonzero(TITLES_COMPARED_MAX) })
        .await
}

pub async fn count_new(
    connection: &mut crate::ReadConnection<'_>,
    loop_id: crate::types::LoopId,
) -> Result<u32, crate::Error> {
    let count: i64 = crate::schema::suggestions::table
        .filter(crate::schema::suggestions::loop_id.eq(loop_id))
        .filter(crate::schema::suggestions::state.eq(crate::types::loops::SuggestionState::New))
        .count()
        .load_one(connection)
        .await?;
    Ok(u32::try_from(count).unwrap_or_else(|_| unreachable!("a count of {count} suggestions")))
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::suggestions)]
struct LoopNewSuggestionCount {
    loop_id: crate::types::LoopId,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    count: i64,
}

pub async fn count_new_for_loops(
    connection: &mut crate::ReadConnection<'_>,
    loop_ids: &[crate::types::LoopId],
) -> Result<std::collections::BTreeMap<crate::types::LoopId, u32>, crate::Error> {
    assert!(loop_ids.len() <= usize::from(crate::queries::loops::ACTIVE_LOOPS_MAX));
    if loop_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let count = u16::try_from(loop_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by ACTIVE_LOOPS_MAX"));
    let rows: Vec<LoopNewSuggestionCount> = crate::schema::suggestions::table
        .filter(crate::schema::suggestions::loop_id.eq_any(loop_ids))
        .filter(crate::schema::suggestions::state.eq(crate::types::loops::SuggestionState::New))
        .group_by(crate::schema::suggestions::loop_id)
        .select(LoopNewSuggestionCount::as_select())
        .load_at_most(connection, count)
        .await?;
    let mut by_loop = std::collections::BTreeMap::new();
    for row in rows {
        assert!(row.count >= 1, "GROUP BY count(*) is positive: {}", row.count);
        let count = u32::try_from(row.count)
            .unwrap_or_else(|_| unreachable!("a count of {} suggestions", row.count));
        assert!(by_loop.insert(row.loop_id, count).is_none(), "grouped by loop_id");
    }
    assert!(by_loop.len() <= loop_ids.len());
    Ok(by_loop)
}

pub async fn list_of_loop(
    connection: &mut crate::ReadConnection<'_>,
    loop_id: crate::types::LoopId,
    limit: std::num::NonZeroU16,
) -> Result<Vec<Suggestion>, crate::Error> {
    assert!(limit.get() <= LISTED_MAX);
    crate::schema::suggestions::table
        .filter(crate::schema::suggestions::loop_id.eq(loop_id))
        .order(crate::schema::suggestions::id.desc())
        .select(Suggestion::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn list_in(
    connection: &mut crate::ReadConnection<'_>,
    states: &[crate::types::loops::SuggestionState],
    limit: std::num::NonZeroU16,
) -> Result<crate::Page<Listed>, crate::Error> {
    assert!(limit <= crate::queries::inbox::ACTIVE_MAX);
    crate::schema::suggestions::table
        .inner_join(
            crate::schema::loops::table
                .on(crate::schema::loops::id.eq(crate::schema::suggestions::loop_id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::projects::id.eq(crate::schema::suggestions::project_id)),
        )
        .filter(crate::schema::suggestions::state.eq_any(states))
        .order((
            crate::schema::suggestions::state_changed_at.desc(),
            crate::schema::suggestions::id.desc(),
        ))
        .select(Listed::as_select())
        .load_page(connection, limit)
        .await
}

pub async fn list_for_summary(
    connection: &mut crate::ReadConnection<'_>,
    states: &[crate::types::loops::SuggestionState],
    limit: std::num::NonZeroU16,
) -> Result<crate::Page<Suggestion>, crate::Error> {
    assert!(limit <= crate::queries::inbox::ACTIVE_MAX);
    crate::schema::suggestions::table
        .filter(crate::schema::suggestions::state.eq_any(states))
        .order((
            crate::schema::suggestions::state_changed_at.desc(),
            crate::schema::suggestions::id.desc(),
        ))
        .select(Suggestion::as_select())
        .load_page(connection, limit)
        .await
}

pub async fn list_for_act_now(
    connection: &mut crate::ReadConnection<'_>,
    states: &[crate::types::loops::SuggestionState],
    watched: &[crate::types::SuggestionId],
) -> Result<crate::Page<Suggestion>, crate::Error> {
    assert_ne!(states, []);
    assert!(watched.len() <= usize::from(crate::queries::inbox::TRACKED_MAX.get()));
    let query = crate::schema::suggestions::table
        .order((
            crate::schema::suggestions::state_changed_at.desc(),
            crate::schema::suggestions::id.desc(),
        ))
        .select(Suggestion::as_select());
    if watched.is_empty() {
        query
            .filter(crate::schema::suggestions::state.eq_any(states))
            .load_page(connection, crate::queries::inbox::ACTIVE_MAX)
            .await
    } else {
        query
            .filter(
                crate::schema::suggestions::state
                    .eq_any(states)
                    .or(crate::schema::suggestions::id.eq_any(watched)),
            )
            .load_page(connection, crate::queries::inbox::ITEMS_MAX)
            .await
    }
}

pub async fn list_tracked(
    connection: &mut crate::ReadConnection<'_>,
    after: Option<crate::types::SuggestionId>,
) -> Result<crate::Page<Listed>, crate::Error> {
    let mut query = crate::schema::suggestions::table
        .inner_join(
            crate::schema::loops::table
                .on(crate::schema::loops::id.eq(crate::schema::suggestions::loop_id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::projects::id.eq(crate::schema::suggestions::project_id)),
        )
        .filter(
            crate::schema::suggestions::state.eq_any(crate::types::loops::SuggestionState::TRACKED),
        )
        .order(crate::schema::suggestions::id.asc())
        .select(Listed::as_select())
        .into_boxed();
    if let Some(after) = after {
        query = query.filter(crate::schema::suggestions::id.gt(after));
    }
    query.load_page(connection, const { nonzero(TRACKED_AT_ONCE_MAX) }).await
}

pub async fn get_by_id(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::SuggestionId,
) -> Result<Option<Detail>, crate::Error> {
    let public_id: crate::types::Uuidv7 = crate::schema::suggestions::table
        .filter(crate::schema::suggestions::id.eq(id))
        .select(crate::schema::suggestions::public_id)
        .load_one(connection)
        .await?;
    get(connection, public_id).await
}

async fn listed(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<Listed>, crate::Error> {
    crate::schema::suggestions::table
        .inner_join(
            crate::schema::loops::table
                .on(crate::schema::loops::id.eq(crate::schema::suggestions::loop_id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::projects::id.eq(crate::schema::suggestions::project_id)),
        )
        .filter(crate::schema::suggestions::public_id.eq(public_id))
        .select(Listed::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn listed_by_id(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::SuggestionId,
) -> Result<Option<Listed>, crate::Error> {
    crate::schema::suggestions::table
        .inner_join(
            crate::schema::loops::table
                .on(crate::schema::loops::id.eq(crate::schema::suggestions::loop_id)),
        )
        .inner_join(
            crate::schema::projects::table
                .on(crate::schema::projects::id.eq(crate::schema::suggestions::project_id)),
        )
        .filter(crate::schema::suggestions::id.eq(id))
        .select(Listed::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<Detail>, crate::Error> {
    let Some(listed) = listed(connection, public_id).await? else {
        return Ok(None);
    };
    let id = listed.suggestion.id;
    let options: Vec<SuggestedOption> = crate::schema::suggestion_options::table
        .filter(crate::schema::suggestion_options::suggestion_id.eq(id))
        .order(crate::schema::suggestion_options::position.asc())
        .select(SuggestedOption::as_select())
        .load_up_to(connection, const { nonzero(OPTIONS_MAX) })
        .await?;
    assert!(options.len() >= OPTIONS_MIN, "a suggestion is stored with its options");
    let signals = crate::schema::suggestion_signals::table
        .filter(crate::schema::suggestion_signals::suggestion_id.eq(id))
        .order(crate::schema::suggestion_signals::position.asc())
        .select(SignalEvidence::as_select())
        .load_up_to(connection, const { nonzero(EVIDENCE_PER_SUGGESTION_MAX) })
        .await?;
    let runs = crate::schema::suggestion_runs::table
        .inner_join(crate::schema::runs::table)
        .filter(crate::schema::suggestion_runs::suggestion_id.eq(id))
        .order(crate::schema::suggestion_runs::position.asc())
        .select(RunEvidence::as_select())
        .load_up_to(connection, const { nonzero(EVIDENCE_PER_SUGGESTION_MAX) })
        .await?;
    let mut events: Vec<Event> = crate::schema::suggestion_events::table
        .filter(crate::schema::suggestion_events::suggestion_id.eq(id))
        .order(crate::schema::suggestion_events::id.desc())
        .select(Event::as_select())
        .load_up_to(connection, const { nonzero(EVENTS_LISTED_MAX) })
        .await?;
    events.reverse();
    let design = crate::queries::designs::get(connection, id).await?;
    let pages = crate::queries::tours::cited_by(connection, id).await?;
    Ok(Some(Detail { listed, options, signals, runs, pages, events, design }))
}

pub(crate) async fn locked(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<Suggestion>, crate::Error> {
    crate::schema::suggestions::table
        .filter(crate::schema::suggestions::public_id.eq(public_id))
        .select(Suggestion::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum ReserveOutcome {
    Reserved { detail: Box<Detail>, until: time::OffsetDateTime },
    NotFound,
    NoSuchOption,
    NeedsVersion,
    NoSuchVersion,
    NotAccessible,
    NotNew(crate::types::loops::SuggestionState),
    BeingStarted { until: time::OffsetDateTime },
}

pub async fn reserve(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    option: usize,
    version: Option<crate::types::Uuidv7>,
) -> Result<ReserveOutcome, crate::Error> {
    let Some(found) = locked(connection, public_id).await? else {
        return Ok(ReserveOutcome::NotFound);
    };
    if found.state != crate::types::loops::SuggestionState::New {
        return Ok(ReserveOutcome::NotNew(found.state));
    }
    let now = connection.now().get();
    if let Some(until) = found.handoff_until.filter(|until| *until > now) {
        return Ok(ReserveOutcome::BeingStarted { until });
    }
    let Some(detail) = get(connection, public_id).await? else {
        return Ok(ReserveOutcome::NotFound);
    };
    if option >= detail.options.len() {
        return Ok(ReserveOutcome::NoSuchOption);
    }
    match (&detail.design, version) {
        (None, None) => {},
        (Some(_), None) => return Ok(ReserveOutcome::NeedsVersion),
        (None, Some(_)) => return Ok(ReserveOutcome::NoSuchVersion),
        (Some(design), Some(version)) => {
            let picked = design.version(version).filter(|found| found.position == position(option));
            match picked {
                None => return Ok(ReserveOutcome::NoSuchVersion),
                Some(picked) if !picked.accessible => return Ok(ReserveOutcome::NotAccessible),
                Some(_) => {},
            }
        },
    }
    let until = now + HANDOFF_LASTS;
    diesel::update(
        crate::schema::suggestions::table.filter(crate::schema::suggestions::id.eq(found.id)),
    )
    .set(crate::schema::suggestions::handoff_until.eq(Some(until)))
    .execute_one(connection)
    .await?;
    Ok(ReserveOutcome::Reserved { detail: Box::new(detail), until })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfiled {
    Refused,
    Unconfirmed,
}

pub async fn release(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SuggestionId,
    until: time::OffsetDateTime,
    why: Unfiled,
) -> Result<bool, crate::Error> {
    let left = match why {
        Unfiled::Refused => None,
        Unfiled::Unconfirmed => Some(connection.now().get()),
    };
    diesel::update(
        crate::schema::suggestions::table
            .filter(crate::schema::suggestions::id.eq(id))
            .filter(crate::schema::suggestions::handoff_until.eq(Some(until))),
    )
    .set(crate::schema::suggestions::handoff_until.eq(left))
    .execute_at_most_one(connection)
    .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filed {
    pub option: usize,
    pub version_id: Option<crate::types::DesignVersionId>,
    pub issue_number: crate::types::PositiveInteger,
    pub issue_url: crate::types::loops::GithubIssueUrl,
}

pub async fn start(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::SuggestionId,
    until: time::OffsetDateTime,
    filed: &Filed,
) -> Result<bool, crate::Error> {
    let state = crate::types::loops::SuggestionState::Started;
    let now = connection.now();
    let started = diesel::update(
        crate::schema::suggestions::table
            .filter(crate::schema::suggestions::id.eq(id))
            .filter(crate::schema::suggestions::state.eq(crate::types::loops::SuggestionState::New))
            .filter(crate::schema::suggestions::handoff_until.eq(Some(until))),
    )
    .set((
        crate::schema::suggestions::state.eq(state),
        crate::schema::suggestions::handoff_until.eq(None::<time::OffsetDateTime>),
        crate::schema::suggestions::chosen_position.eq(Some(position(filed.option))),
        crate::schema::suggestions::chosen_version_id.eq(filed.version_id),
        crate::schema::suggestions::issue_number.eq(Some(filed.issue_number)),
        crate::schema::suggestions::issue_url.eq(Some(&filed.issue_url)),
        crate::schema::suggestions::state_changed_at.eq(now),
    ))
    .execute_at_most_one(connection)
    .await?;
    if started {
        crate::queries::analyses::cancel_revisions(connection, id).await?;
        record(connection, id, state).await?;
    }
    Ok(started)
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerOutcome {
    Answered,
    NotFound,
    WrongState(crate::types::loops::SuggestionState),
    BeingStarted,
}

pub async fn dismiss(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    reason: &crate::types::analyses::AnalystProse,
) -> Result<AnswerOutcome, crate::Error> {
    let Some(found) = locked(connection, public_id).await? else {
        return Ok(AnswerOutcome::NotFound);
    };
    if found.state != crate::types::loops::SuggestionState::New {
        return Ok(AnswerOutcome::WrongState(found.state));
    }
    let now = connection.now();
    if found.handoff_until.is_some_and(|until| until > now.get()) {
        return Ok(AnswerOutcome::BeingStarted);
    }
    let state = crate::types::loops::SuggestionState::Dismissed;
    diesel::update(
        crate::schema::suggestions::table.filter(crate::schema::suggestions::id.eq(found.id)),
    )
    .set((
        crate::schema::suggestions::state.eq(state),
        crate::schema::suggestions::handoff_until.eq(None::<time::OffsetDateTime>),
        crate::schema::suggestions::dismiss_reason.eq(Some(reason)),
        crate::schema::suggestions::state_changed_at.eq(now),
    ))
    .execute_one(connection)
    .await?;
    crate::queries::analyses::cancel_revisions(connection, found.id).await?;
    record(connection, found.id, state).await?;
    Ok(AnswerOutcome::Answered)
}

pub async fn reflect(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    outcome: crate::types::loops::SuggestionOutcome,
    note: Option<&crate::types::analyses::AnalystProse>,
) -> Result<AnswerOutcome, crate::Error> {
    let Some(found) = locked(connection, public_id).await? else {
        return Ok(AnswerOutcome::NotFound);
    };
    if !found.state.awaits_reflection() {
        return Ok(AnswerOutcome::WrongState(found.state));
    }
    let state = crate::types::loops::SuggestionState::Reflected;
    let now = connection.now();
    diesel::update(
        crate::schema::suggestions::table.filter(crate::schema::suggestions::id.eq(found.id)),
    )
    .set((
        crate::schema::suggestions::state.eq(state),
        crate::schema::suggestions::outcome.eq(Some(outcome)),
        crate::schema::suggestions::outcome_note.eq(note),
        crate::schema::suggestions::state_changed_at.eq(now),
    ))
    .execute_one(connection)
    .await?;
    record(connection, found.id, state).await?;
    Ok(AnswerOutcome::Answered)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Started,
    InProgress(crate::types::PositiveInteger),
    ReadyForReview(crate::types::PositiveInteger),
    Merged(crate::types::PositiveInteger),
    Closed,
}

impl Progress {
    #[must_use]
    pub const fn state(self) -> crate::types::loops::SuggestionState {
        match self {
            Self::Started => crate::types::loops::SuggestionState::Started,
            Self::InProgress(_) => crate::types::loops::SuggestionState::InProgress,
            Self::ReadyForReview(_) => crate::types::loops::SuggestionState::ReadyForReview,
            Self::Merged(_) => crate::types::loops::SuggestionState::Merged,
            Self::Closed => crate::types::loops::SuggestionState::Closed,
        }
    }

    #[must_use]
    pub const fn pull_request(self) -> Option<crate::types::PositiveInteger> {
        match self {
            Self::Started | Self::Closed => None,
            Self::InProgress(number) | Self::ReadyForReview(number) | Self::Merged(number) => {
                Some(number)
            },
        }
    }
}

pub async fn track(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    progress: Progress,
) -> Result<bool, crate::Error> {
    let Some(found) = locked(connection, public_id).await? else {
        return Ok(false);
    };
    let (state, pull_request) = (progress.state(), progress.pull_request());
    if !found.state.is_tracked()
        || (found.state == state && found.pull_request_number == pull_request)
    {
        return Ok(false);
    }
    let now = connection.now().get();
    let changed_at = if found.state == state { found.state_changed_at } else { now };
    diesel::update(
        crate::schema::suggestions::table.filter(crate::schema::suggestions::id.eq(found.id)),
    )
    .set((
        crate::schema::suggestions::state.eq(state),
        crate::schema::suggestions::pull_request_number.eq(pull_request),
        crate::schema::suggestions::state_changed_at.eq(changed_at),
    ))
    .execute_one(connection)
    .await?;
    if found.state != state {
        record(connection, found.id, state).await?;
    }
    Ok(true)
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
#[diesel(table_name = crate::schema::runs)]
pub struct RunRef {
    pub id: crate::types::RunId,
    pub public_id: crate::types::Uuidv7,
}

pub async fn runs_of_project(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    public_ids: &[crate::types::Uuidv7],
) -> Result<Vec<RunRef>, crate::Error> {
    if public_ids.is_empty() {
        return Ok(Vec::new());
    }
    crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::runs::public_id.eq_any(public_ids))
        .select(RunRef::as_select())
        .load_up_to(connection, const { nonzero(LISTED_MAX) })
        .await
}
