use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LIST_RUNS_LIMIT_MAX: u16 = 100;
pub const JOBS_PER_RUN_MAX: u16 = 256;
pub const ARTIFACTS_PER_QUERY_MAX: u16 = 500;
pub const BATCH_TICK_LIMIT: u16 = 64;
pub const RETENTION_BATCH_MAX: u16 = 500;

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::runs, check_for_backend(diesel::pg::Pg))]
pub struct RunRow {
    pub id: crate::types::RunId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub ref_name: crate::types::GitRefName,
    pub head_sha: crate::types::Commit,
    pub base_sha: Option<crate::types::Commit>,
    pub pr_number: Option<crate::types::PositiveInteger>,
    pub actor: crate::types::GithubActor,
    pub state: crate::types::RunState,
    pub cancel_reason: Option<crate::types::RunCancelReason>,
    pub version: crate::types::PositiveBigint,
    pub created_at: time::OffsetDateTime,
    pub started_at: Option<time::OffsetDateTime>,
    pub finished_at: Option<time::OffsetDateTime>,
    pub updated_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs, check_for_backend(diesel::pg::Pg))]
pub struct JobRow {
    pub id: crate::types::JobId,
    pub public_id: crate::types::Uuidv7,
    pub run_id: crate::types::RunId,
    pub target_id: Option<crate::types::TargetId>,
    pub name: crate::types::JobName,
    pub kind: crate::types::JobKind,
    pub depends_on: Vec<Option<String>>,
    pub required_arch: crate::types::WorkerArch,
    pub required_labels: Vec<Option<String>>,
    pub spec_json: serde_json::Value,
    pub state: crate::types::JobState,
    pub attempt: crate::types::NonNegativeSmallint,
    pub max_attempts: crate::types::PositiveSmallint,
    pub worker_id: Option<crate::types::WorkerId>,
    pub lease_id: crate::types::NonNegativeBigint,
    pub lease_expires_at: Option<time::OffsetDateTime>,
    pub github_check_run_id: Option<crate::types::PositiveBigint>,
    pub summary_markdown: Option<crate::types::SummaryMarkdown>,
    pub summary_json: serde_json::Value,
    pub exit_code: Option<i32>,
    pub created_at: time::OffsetDateTime,
    pub started_at: Option<time::OffsetDateTime>,
    pub stopping_at: Option<time::OffsetDateTime>,
    pub finished_at: Option<time::OffsetDateTime>,
    pub updated_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_artifacts, check_for_backend(diesel::pg::Pg))]
pub struct JobArtifactRow {
    pub id: crate::types::JobArtifactId,
    pub public_id: crate::types::Uuidv7,
    pub job_id: crate::types::JobId,
    pub kind: crate::types::ArtifactKind,
    pub relative_path: crate::types::ArtifactRelativePath,
    pub size_bytes: crate::types::NonNegativeBigint,
    pub sha256: crate::types::Sha256Digest,
    pub metadata_json: serde_json::Value,
    pub acknowledged_at: Option<time::OffsetDateTime>,
    pub created_at: time::OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct NewRun {
    pub project_id: crate::types::ProjectId,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub ref_name: crate::types::GitRefName,
    pub head_sha: crate::types::Commit,
    pub base_sha: Option<crate::types::Commit>,
    pub pr_number: Option<crate::types::PositiveInteger>,
    pub actor: crate::types::GithubActor,
}

#[derive(Debug, Clone)]
pub struct NewJob {
    pub run_id: crate::types::RunId,
    pub target_id: Option<crate::types::TargetId>,
    pub name: crate::types::JobName,
    pub kind: crate::types::JobKind,
    pub depends_on: Vec<String>,
    pub required_arch: crate::types::WorkerArch,
    pub required_labels: Vec<String>,
    pub spec_json: serde_json::Value,
    pub max_attempts: crate::types::PositiveSmallint,
}

#[derive(Debug, Clone)]
pub struct NewJobArtifact {
    pub job_id: crate::types::JobId,
    pub kind: crate::types::ArtifactKind,
    pub relative_path: crate::types::ArtifactRelativePath,
    pub size_bytes: crate::types::NonNegativeBigint,
    pub sha256: crate::types::Sha256Digest,
    pub metadata_json: serde_json::Value,
}

pub async fn insert_run(
    connection: &mut crate::WriteConnection<'_>,
    input: &NewRun,
) -> Result<RunRow, crate::Error> {
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    let version = crate::types::PositiveBigint::try_from(1_i64)
        .unwrap_or_else(|_| unreachable!("1 is a positive bigint"));
    diesel::insert_into(crate::schema::runs::table)
        .values((
            crate::schema::runs::public_id.eq(public_id),
            crate::schema::runs::project_id.eq(input.project_id),
            crate::schema::runs::trigger_event.eq(input.trigger_event),
            crate::schema::runs::ref_name.eq(&input.ref_name),
            crate::schema::runs::head_sha.eq(input.head_sha),
            crate::schema::runs::base_sha.eq(input.base_sha),
            crate::schema::runs::pr_number.eq(input.pr_number),
            crate::schema::runs::actor.eq(&input.actor),
            crate::schema::runs::state.eq(crate::types::RunState::Pending),
            crate::schema::runs::cancel_reason.eq(Option::<crate::types::RunCancelReason>::None),
            crate::schema::runs::version.eq(version),
            crate::schema::runs::created_at.eq(now),
            crate::schema::runs::started_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::runs::finished_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::runs::updated_at.eq(now),
        ))
        .returning(RunRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn insert_job(
    connection: &mut crate::WriteConnection<'_>,
    input: &NewJob,
) -> Result<JobRow, crate::Error> {
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    let zero_attempt = crate::types::NonNegativeSmallint::try_from(0_i16)
        .unwrap_or_else(|_| unreachable!("0 is non-negative"));
    let zero_lease = crate::types::NonNegativeBigint::try_from(0_i64)
        .unwrap_or_else(|_| unreachable!("0 is non-negative"));
    let empty_summary = serde_json::json!({});
    let depends_on: Vec<Option<&str>> =
        input.depends_on.iter().map(String::as_str).map(Some).collect();
    let required_labels: Vec<Option<&str>> =
        input.required_labels.iter().map(String::as_str).map(Some).collect();
    diesel::insert_into(crate::schema::jobs::table)
        .values((
            crate::schema::jobs::public_id.eq(public_id),
            crate::schema::jobs::run_id.eq(input.run_id),
            crate::schema::jobs::target_id.eq(input.target_id),
            crate::schema::jobs::name.eq(&input.name),
            crate::schema::jobs::kind.eq(input.kind),
            crate::schema::jobs::depends_on.eq(&depends_on),
            crate::schema::jobs::required_arch.eq(input.required_arch),
            crate::schema::jobs::required_labels.eq(&required_labels),
            crate::schema::jobs::spec_json.eq(&input.spec_json),
            crate::schema::jobs::state.eq(crate::types::JobState::Queued),
            crate::schema::jobs::attempt.eq(zero_attempt),
            crate::schema::jobs::max_attempts.eq(input.max_attempts),
            crate::schema::jobs::worker_id.eq(Option::<crate::types::WorkerId>::None),
            crate::schema::jobs::lease_id.eq(zero_lease),
            crate::schema::jobs::lease_expires_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::jobs::github_check_run_id
                .eq(Option::<crate::types::PositiveBigint>::None),
            crate::schema::jobs::summary_markdown.eq(Option::<crate::types::SummaryMarkdown>::None),
            crate::schema::jobs::summary_json.eq(empty_summary),
            crate::schema::jobs::exit_code.eq(Option::<i32>::None),
            crate::schema::jobs::created_at.eq(now),
            crate::schema::jobs::started_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::jobs::stopping_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::jobs::finished_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::jobs::updated_at.eq(now),
        ))
        .returning(JobRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn get_run_by_public_id(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<RunRow>, crate::Error> {
    crate::schema::runs::table
        .filter(crate::schema::runs::public_id.eq(public_id))
        .select(RunRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list_runs(
    connection: &mut crate::ReadConnection<'_>,
    project_id: Option<crate::types::ProjectId>,
    state: Option<crate::types::RunState>,
    limit: u16,
) -> Result<Vec<RunRow>, crate::Error> {
    let capped = limit.min(LIST_RUNS_LIMIT_MAX);
    let mut query = crate::schema::runs::table
        .select(RunRow::as_select())
        .order(crate::schema::runs::id.desc())
        .limit(i64::from(capped))
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::runs::project_id.eq(pid));
    }
    if let Some(filter_state) = state {
        query = query.filter(crate::schema::runs::state.eq(filter_state));
    }
    query.load_at_most(connection, capped).await
}

pub async fn list_jobs_for_run(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Vec<JobRow>, crate::Error> {
    crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .order(crate::schema::jobs::id.asc())
        .select(JobRow::as_select())
        .load_at_most(connection, JOBS_PER_RUN_MAX)
        .await
}

pub async fn cancel_run(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    reason: crate::types::RunCancelReason,
) -> Result<Option<(RunRow, Vec<JobRow>)>, crate::Error> {
    let now = connection.now();
    let existing = crate::schema::runs::table
        .filter(crate::schema::runs::public_id.eq(public_id))
        .select(RunRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(run) = existing else {
        return Ok(None);
    };
    let next_version =
        crate::types::PositiveBigint::try_from(*run.version + 1).unwrap_or(run.version);
    let updated_run = match run.state {
        crate::types::RunState::Pending | crate::types::RunState::Running => {
            diesel::update(crate::schema::runs::table.find(run.id))
                .set((
                    crate::schema::runs::state.eq(crate::types::RunState::Cancelled),
                    crate::schema::runs::cancel_reason.eq(Some(reason)),
                    crate::schema::runs::version.eq(next_version),
                    crate::schema::runs::finished_at.eq(Some(now)),
                    crate::schema::runs::updated_at.eq(now),
                ))
                .returning(RunRow::as_returning())
                .get_one(connection)
                .await?
        },
        crate::types::RunState::Succeeded
        | crate::types::RunState::Failed
        | crate::types::RunState::Cancelled => run,
    };

    let active_states = [
        crate::types::JobState::Queued,
        crate::types::JobState::Leased,
        crate::types::JobState::Running,
        crate::types::JobState::Stopping,
    ];
    let cancelled_jobs = diesel::update(
        crate::schema::jobs::table.filter(
            crate::schema::jobs::run_id
                .eq(updated_run.id)
                .and(crate::schema::jobs::state.eq_any(active_states)),
        ),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::JobState::Cancelled),
        crate::schema::jobs::lease_expires_at.eq(Option::<time::OffsetDateTime>::None),
        crate::schema::jobs::finished_at.eq(Some(now)),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .execute_at_most(connection, usize::from(JOBS_PER_RUN_MAX))
    .await?;
    assert!(cancelled_jobs <= usize::from(JOBS_PER_RUN_MAX));

    let jobs = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(updated_run.id))
        .order(crate::schema::jobs::id.asc())
        .select(JobRow::as_select())
        .load_at_most(connection, JOBS_PER_RUN_MAX)
        .await?;

    Ok(Some((updated_run, jobs)))
}

pub async fn insert_job_artifact(
    connection: &mut crate::WriteConnection<'_>,
    input: &NewJobArtifact,
) -> Result<JobArtifactRow, crate::Error> {
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    diesel::insert_into(crate::schema::job_artifacts::table)
        .values((
            crate::schema::job_artifacts::public_id.eq(public_id),
            crate::schema::job_artifacts::job_id.eq(input.job_id),
            crate::schema::job_artifacts::kind.eq(input.kind),
            crate::schema::job_artifacts::relative_path.eq(&input.relative_path),
            crate::schema::job_artifacts::size_bytes.eq(input.size_bytes),
            crate::schema::job_artifacts::sha256.eq(input.sha256),
            crate::schema::job_artifacts::metadata_json.eq(&input.metadata_json),
            crate::schema::job_artifacts::acknowledged_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::job_artifacts::created_at.eq(now),
        ))
        .returning(JobArtifactRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn list_artifacts_for_run(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
    kind: Option<crate::types::ArtifactKind>,
    unacknowledged_only: bool,
) -> Result<Vec<JobArtifactRow>, crate::Error> {
    let job_ids: Vec<crate::types::JobId> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(run_id))
        .select(crate::schema::jobs::id)
        .load_at_most(connection, JOBS_PER_RUN_MAX)
        .await?;
    if job_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = crate::schema::job_artifacts::table
        .filter(crate::schema::job_artifacts::job_id.eq_any(job_ids))
        .order(crate::schema::job_artifacts::id.asc())
        .select(JobArtifactRow::as_select())
        .limit(i64::from(ARTIFACTS_PER_QUERY_MAX))
        .into_boxed();
    if let Some(filter_kind) = kind {
        query = query.filter(crate::schema::job_artifacts::kind.eq(filter_kind));
    }
    if unacknowledged_only {
        query = query.filter(crate::schema::job_artifacts::acknowledged_at.is_null());
    }
    query.load_at_most(connection, ARTIFACTS_PER_QUERY_MAX).await
}

pub async fn acknowledge_crash(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<JobArtifactRow>, crate::Error> {
    let now = connection.now();
    let existing = crate::schema::job_artifacts::table
        .filter(
            crate::schema::job_artifacts::public_id
                .eq(public_id)
                .and(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::Crash)),
        )
        .select(JobArtifactRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(artifact) = existing else {
        return Ok(None);
    };
    if artifact.acknowledged_at.is_some() {
        return Ok(Some(artifact));
    }
    let updated = diesel::update(crate::schema::job_artifacts::table.find(artifact.id))
        .set(crate::schema::job_artifacts::acknowledged_at.eq(Some(now)))
        .returning(JobArtifactRow::as_returning())
        .get_one(connection)
        .await?;
    Ok(Some(updated))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchTickSummary {
    pub moved_to_stopping: usize,
    pub preempted: usize,
}

pub async fn tick_expired_batch_jobs(
    connection: &mut crate::WriteConnection<'_>,
    grace_period: std::time::Duration,
) -> Result<BatchTickSummary, crate::Error> {
    let now = connection.now();
    let batch_kinds = [crate::types::JobKind::Fuzz, crate::types::JobKind::Mutation];
    let active_states = [crate::types::JobState::Running, crate::types::JobState::Stopping];

    let expired: Vec<JobRow> = crate::schema::jobs::table
        .filter(
            crate::schema::jobs::kind
                .eq_any(batch_kinds)
                .and(crate::schema::jobs::state.eq_any(active_states))
                .and(crate::schema::jobs::lease_expires_at.le(now)),
        )
        .order(crate::schema::jobs::lease_expires_at.asc())
        .limit(i64::from(BATCH_TICK_LIMIT))
        .select(JobRow::as_select())
        .load_at_most(connection, BATCH_TICK_LIMIT)
        .await?;

    let mut moved_to_stopping = 0_usize;
    let mut preempted = 0_usize;
    let grace =
        time::Duration::try_from(grace_period).unwrap_or_else(|_| time::Duration::seconds(30));

    for job in expired {
        match job.state {
            crate::types::JobState::Running => {
                let next_expiry = now.get().checked_add(grace).unwrap_or_else(|| now.get());
                let updated = diesel::update(
                    crate::schema::jobs::table.filter(
                        crate::schema::jobs::id
                            .eq(job.id)
                            .and(crate::schema::jobs::lease_id.eq(job.lease_id))
                            .and(crate::schema::jobs::state.eq(crate::types::JobState::Running)),
                    ),
                )
                .set((
                    crate::schema::jobs::state.eq(crate::types::JobState::Stopping),
                    crate::schema::jobs::stopping_at.eq(Some(now)),
                    crate::schema::jobs::lease_expires_at.eq(Some(next_expiry)),
                    crate::schema::jobs::updated_at.eq(now),
                ))
                .execute_at_most(connection, 1)
                .await?;
                moved_to_stopping = moved_to_stopping.saturating_add(updated);
            },
            crate::types::JobState::Stopping => {
                let updated = diesel::update(
                    crate::schema::jobs::table.filter(
                        crate::schema::jobs::id
                            .eq(job.id)
                            .and(crate::schema::jobs::lease_id.eq(job.lease_id))
                            .and(crate::schema::jobs::state.eq(crate::types::JobState::Stopping)),
                    ),
                )
                .set((
                    crate::schema::jobs::state.eq(crate::types::JobState::Preempted),
                    crate::schema::jobs::lease_expires_at.eq(Option::<time::OffsetDateTime>::None),
                    crate::schema::jobs::finished_at.eq(Some(now)),
                    crate::schema::jobs::updated_at.eq(now),
                ))
                .execute_at_most(connection, 1)
                .await?;
                preempted = preempted.saturating_add(updated);
            },
            crate::types::JobState::Queued
            | crate::types::JobState::Leased
            | crate::types::JobState::Succeeded
            | crate::types::JobState::Failed
            | crate::types::JobState::Cancelled
            | crate::types::JobState::TimedOut
            | crate::types::JobState::WorkerLost
            | crate::types::JobState::Crashed
            | crate::types::JobState::Incomplete
            | crate::types::JobState::Preempted => unreachable!(),
        }
    }

    Ok(BatchTickSummary { moved_to_stopping, preempted })
}

pub async fn list_retention_artifacts(
    connection: &mut crate::WriteConnection<'_>,
) -> Result<Vec<JobArtifactRow>, crate::Error> {
    crate::schema::job_artifacts::table
        .order(crate::schema::job_artifacts::created_at.asc())
        .limit(i64::from(RETENTION_BATCH_MAX))
        .select(JobArtifactRow::as_select())
        .load_at_most(connection, RETENTION_BATCH_MAX)
        .await
}

pub async fn delete_artifacts_by_ids(
    connection: &mut crate::WriteConnection<'_>,
    ids: &[crate::types::JobArtifactId],
) -> Result<usize, crate::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let max_delete = ids.len().min(usize::from(RETENTION_BATCH_MAX));
    diesel::delete(
        crate::schema::job_artifacts::table.filter(crate::schema::job_artifacts::id.eq_any(ids)),
    )
    .execute_at_most(connection, max_delete)
    .await
}
