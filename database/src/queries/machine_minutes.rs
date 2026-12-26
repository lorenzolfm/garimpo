use crate::Run as _;
use diesel::PgAnyJsonExpressionMethods as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::job_attempt_resources::table, crate::schema::jobs::table);

pub const RECENT_PULL_REQUEST_RUNS_MAX: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(300).unwrap();
pub const DEFAULT_BRANCH_LOOKBACK_DAYS: i64 = 30;
pub const COMPARED_NAMES_MAX: u16 = 4_096;

const JOB_BUILDS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(20_000).unwrap();

const _: () = assert!(DEFAULT_BRANCH_LOOKBACK_DAYS > 0);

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
pub struct PullRequestRun {
    pub id: crate::types::RunId,
    #[diesel(select_expression = crate::schema::runs::pr_number.assume_not_null())]
    #[diesel(select_expression_type = diesel::dsl::AssumeNotNull<crate::schema::runs::pr_number>)]
    pub pr_number: crate::types::PositiveInteger,
    pub state: crate::types::RunState,
}

pub async fn list_finished_pull_request_runs(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    newest: crate::types::RunId,
) -> Result<Vec<PullRequestRun>, crate::Error> {
    crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::runs::trigger_event.eq(crate::types::RunTriggerEvent::PullRequest))
        .filter(crate::schema::runs::id.le(newest))
        .filter(crate::schema::runs::state.ne_all(crate::types::RunState::UNFINISHED))
        .filter(crate::schema::runs::pr_number.is_not_null())
        .select(PullRequestRun::as_select())
        .order(crate::schema::runs::id.desc())
        .load_up_to(connection, RECENT_PULL_REQUEST_RUNS_MAX)
        .await
}

pub async fn get_latest_pull_request_run(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    pr_number: crate::types::PositiveInteger,
) -> Result<Option<PullRequestRun>, crate::Error> {
    let runs: Vec<PullRequestRun> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::runs::trigger_event.eq(crate::types::RunTriggerEvent::PullRequest))
        .filter(crate::schema::runs::pr_number.eq(Some(pr_number)))
        .select(PullRequestRun::as_select())
        .order(crate::schema::runs::id.desc())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    Ok(runs.into_iter().next())
}

pub async fn list_merged(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    numbers: &std::collections::BTreeSet<crate::types::PositiveInteger>,
) -> Result<std::collections::BTreeSet<crate::types::PositiveInteger>, crate::Error> {
    assert!(numbers.len() <= usize::from(RECENT_PULL_REQUEST_RUNS_MAX.get()));
    let numbers: std::collections::BTreeMap<crate::types::PositiveBigint, _> = numbers
        .iter()
        .map(|&number| {
            let wide = crate::types::PositiveBigint::try_from(i64::from(*number))
                .unwrap_or_else(|_| unreachable!("a positive integer is a positive bigint"));
            (wide, number)
        })
        .collect();
    let asked: Vec<crate::types::PositiveBigint> = numbers.keys().copied().collect();
    let merged: Vec<crate::types::PositiveBigint> = crate::schema::project_pull_requests::table
        .filter(crate::schema::project_pull_requests::project_id.eq(project_id))
        .filter(crate::schema::project_pull_requests::number.eq_any(&asked))
        .filter(
            crate::schema::project_pull_requests::state.eq(crate::types::PullRequestState::Merged),
        )
        .select(crate::schema::project_pull_requests::number)
        .load_at_most(connection, RECENT_PULL_REQUEST_RUNS_MAX.get())
        .await?;
    Ok(merged.iter().filter_map(|number| numbers.get(number).copied()).collect())
}

pub async fn list_planned_names(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
    names: &[&crate::types::JobName],
) -> Result<std::collections::BTreeSet<crate::types::JobName>, crate::Error> {
    assert!(run_ids.len() <= usize::from(RECENT_PULL_REQUEST_RUNS_MAX.get()));
    assert!(names.len() <= usize::from(COMPARED_NAMES_MAX));
    let planned: Vec<crate::types::JobName> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq_any(run_ids))
        .filter(crate::schema::jobs::name.eq_any(names))
        .filter(crate::schema::jobs::kind.eq_any(crate::types::JobKind::CI))
        .select(crate::schema::jobs::name)
        .distinct()
        .load_at_most(connection, COMPARED_NAMES_MAX)
        .await?;
    assert!(planned.len() <= names.len());
    Ok(planned.into_iter().collect())
}

type SpecText = diesel::dsl::Nullable<
    diesel::dsl::RetrieveAsText<crate::schema::jobs::spec_json, &'static str>,
>;

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_attempt_resources)]
pub struct JobBuild {
    #[diesel(select_expression = crate::schema::jobs::run_id)]
    #[diesel(select_expression_type = crate::schema::jobs::run_id)]
    pub run_id: crate::types::RunId,
    pub job_name: crate::types::JobName,
    #[diesel(
        select_expression = crate::schema::jobs::spec_json
            .retrieve_as_text("drv_path")
            .nullable(),
        select_expression_type = SpecText,
    )]
    pub drv_path: Option<String>,
    pub from_cache: bool,
    pub wall_time_ms: Option<crate::types::PositiveBigint>,
    pub cpu_time_ms: Option<crate::types::PositiveBigint>,
}

pub async fn list_run_builds(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<JobBuild>, crate::Error> {
    assert!(run_ids.len() <= usize::from(RECENT_PULL_REQUEST_RUNS_MAX.get()));
    crate::schema::job_attempt_resources::table
        .inner_join(
            crate::schema::jobs::table
                .on(crate::schema::job_attempt_resources::job_id.eq(crate::schema::jobs::id)),
        )
        .filter(crate::schema::jobs::run_id.eq_any(run_ids))
        .filter(crate::schema::job_attempt_resources::outcome.eq(crate::types::JobState::Succeeded))
        .filter(crate::schema::job_attempt_resources::job_kind.eq_any(crate::types::JobKind::CI))
        .select(JobBuild::as_select())
        .order((
            crate::schema::jobs::run_id.desc(),
            crate::schema::job_attempt_resources::job_id.desc(),
            crate::schema::job_attempt_resources::attempt.desc(),
        ))
        .load_up_to(connection, JOB_BUILDS_MAX)
        .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_attempt_resources)]
pub struct DefaultBranchBuild {
    pub job_name: crate::types::JobName,
    pub wall_time_ms: Option<crate::types::PositiveBigint>,
    pub cpu_time_ms: Option<crate::types::PositiveBigint>,
}

pub async fn list_default_branch_builds(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    names: &[&crate::types::JobName],
) -> Result<Vec<DefaultBranchBuild>, crate::Error> {
    assert!(names.len() <= usize::from(COMPARED_NAMES_MAX));
    let since = connection.now().get() - time::Duration::days(DEFAULT_BRANCH_LOOKBACK_DAYS);
    crate::schema::job_attempt_resources::table
        .filter(crate::schema::job_attempt_resources::project_id.eq(project_id))
        .filter(crate::schema::job_attempt_resources::job_name.eq_any(names))
        .filter(crate::schema::job_attempt_resources::outcome.eq(crate::types::JobState::Succeeded))
        .filter(crate::schema::job_attempt_resources::is_default_branch.eq(true))
        .filter(crate::schema::job_attempt_resources::from_cache.eq(false))
        .filter(crate::schema::job_attempt_resources::job_kind.eq_any(crate::types::JobKind::CI))
        .filter(crate::schema::job_attempt_resources::recorded_at.ge(since))
        .select(DefaultBranchBuild::as_select())
        .order((
            crate::schema::job_attempt_resources::recorded_at.desc(),
            crate::schema::job_attempt_resources::job_id.desc(),
            crate::schema::job_attempt_resources::attempt.desc(),
        ))
        .load_up_to(connection, JOB_BUILDS_MAX)
        .await
}

pub async fn get_check_run_id(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<crate::types::PositiveBigint>, crate::Error> {
    crate::schema::run_machine_minutes_checks::table
        .filter(crate::schema::run_machine_minutes_checks::run_id.eq(run_id))
        .select(crate::schema::run_machine_minutes_checks::github_check_run_id)
        .load_at_most_one(connection)
        .await
}

pub async fn set_check_run_id(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::RunId,
    check_run_id: crate::types::PositiveBigint,
) -> Result<crate::queries::ci_runs::SetCheckRunIdOutcome, crate::Error> {
    if let Some(existing_id) = get_check_run_id(connection, run_id).await? {
        return Ok(crate::queries::ci_runs::SetCheckRunIdOutcome::AlreadySet(existing_id));
    }
    diesel::insert_into(crate::schema::run_machine_minutes_checks::table)
        .values((
            crate::schema::run_machine_minutes_checks::run_id.eq(run_id),
            crate::schema::run_machine_minutes_checks::github_check_run_id.eq(check_run_id),
        ))
        .execute_one(connection)
        .await?;
    Ok(crate::queries::ci_runs::SetCheckRunIdOutcome::Updated)
}
