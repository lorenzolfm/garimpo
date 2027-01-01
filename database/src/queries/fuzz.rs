use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const PROJECT_CRASHES_MAX: u16 = 500;
pub const PROJECT_FUZZ_JOBS_MAX: u16 = 500;
pub const JOB_IDS_BATCH_MAX: u16 = 512;
pub const RUN_IDS_BATCH_MAX: u16 = 1024;
pub const JOB_LOG_CHUNKS_FALLBACK_MAX: u16 = 64;

const ARTIFACTS_CHUNK_JOBS: usize = 32;
const ARTIFACTS_PER_CHUNK_MAX: u16 = 2048;

const _: () = assert!(PROJECT_CRASHES_MAX > 0);
const _: () = assert!(PROJECT_FUZZ_JOBS_MAX > 0);
const _: () = assert!(JOB_IDS_BATCH_MAX >= PROJECT_CRASHES_MAX);
const _: () = assert!(JOB_IDS_BATCH_MAX >= PROJECT_FUZZ_JOBS_MAX);
const _: () = assert!(JOB_IDS_BATCH_MAX >= crate::queries::runs::JOBS_PER_RUN_MAX * 2);
const _: () = assert!(RUN_IDS_BATCH_MAX >= PROJECT_FUZZ_JOBS_MAX + PROJECT_CRASHES_MAX);
const _: () = assert!(ARTIFACTS_CHUNK_JOBS > 0);
const _: () = assert!(crate::queries::runs::ARTIFACTS_PER_JOB_MAX == 64);
const _: () = assert!(ARTIFACTS_CHUNK_JOBS * 64 <= 2048);
const _: () = assert!(ARTIFACTS_PER_CHUNK_MAX == 2048);
const _: () = assert!(JOB_LOG_CHUNKS_FALLBACK_MAX > 0);

const fn nonzero_u16(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

const PROJECT_CRASHES_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(PROJECT_CRASHES_MAX);
const PROJECT_FUZZ_JOBS_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(PROJECT_FUZZ_JOBS_MAX);
const ARTIFACTS_PER_CHUNK_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(ARTIFACTS_PER_CHUNK_MAX);
const JOB_LOG_CHUNKS_FALLBACK_MAX_NZ: std::num::NonZeroU16 =
    nonzero_u16(JOB_LOG_CHUNKS_FALLBACK_MAX);

pub const COMPARABLE_FUZZ_JOB_STATES: [crate::types::JobState; 5] = [
    crate::types::JobState::Succeeded,
    crate::types::JobState::Crashed,
    crate::types::JobState::TimedOut,
    crate::types::JobState::Incomplete,
    crate::types::JobState::Preempted,
];

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_log_chunks)]
pub struct JobLogChunkDataRow {
    pub data: crate::types::ci::JobLogChunkData,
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
#[diesel(table_name = crate::schema::jobs)]
pub struct TargetJobStateRow {
    #[diesel(select_expression = crate::schema::targets::id)]
    pub target_id: crate::types::TargetId,
    pub state: crate::types::JobState,
}

pub async fn get_run_by_id(
    connection: &mut crate::ReadConnection<'_>,
    run_id: crate::types::RunId,
) -> Result<Option<crate::queries::runs::RunRow>, crate::Error> {
    crate::schema::runs::table
        .find(run_id)
        .select(crate::queries::runs::RunRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_job_by_id(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<Option<crate::queries::runs::JobRow>, crate::Error> {
    crate::schema::jobs::table
        .find(job_id)
        .select(crate::queries::runs::JobRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_project_by_id(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Option<crate::queries::projects::ProjectRow>, crate::Error> {
    crate::schema::projects::table
        .find(project_id)
        .select(crate::queries::projects::ProjectRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list_jobs_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    job_ids: &[crate::types::JobId],
) -> Result<Vec<crate::queries::runs::JobRow>, crate::Error> {
    if job_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(job_ids.len() <= usize::from(JOB_IDS_BATCH_MAX));
    let count = u16::try_from(job_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by JOB_IDS_BATCH_MAX"));
    crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq_any(job_ids))
        .select(crate::queries::runs::JobRow::as_select())
        .load_at_most(connection, count)
        .await
}

pub async fn list_runs_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    run_ids: &[crate::types::RunId],
) -> Result<Vec<crate::queries::runs::RunRow>, crate::Error> {
    if run_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(run_ids.len() <= usize::from(RUN_IDS_BATCH_MAX));
    let count = u16::try_from(run_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by RUN_IDS_BATCH_MAX"));
    crate::schema::runs::table
        .filter(crate::schema::runs::id.eq_any(run_ids))
        .select(crate::queries::runs::RunRow::as_select())
        .load_at_most(connection, count)
        .await
}

pub async fn list_artifacts_for_jobs(
    connection: &mut crate::ReadConnection<'_>,
    job_ids: &[crate::types::JobId],
) -> Result<Vec<crate::queries::runs::JobArtifactRow>, crate::Error> {
    if job_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(job_ids.len() <= usize::from(JOB_IDS_BATCH_MAX));
    let mut rows = Vec::new();
    for chunk in job_ids.chunks(ARTIFACTS_CHUNK_JOBS) {
        let mut batch = crate::schema::job_artifacts::table
            .filter(crate::schema::job_artifacts::job_id.eq_any(chunk))
            .order(crate::schema::job_artifacts::id.desc())
            .select(crate::queries::runs::JobArtifactRow::as_select())
            .load_up_to(connection, ARTIFACTS_PER_CHUNK_MAX_NZ)
            .await?;
        rows.append(&mut batch);
    }
    Ok(rows)
}

pub async fn list_fuzz_jobs_for_project(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<crate::queries::runs::JobRow>, crate::Error> {
    crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::jobs::kind.eq(crate::types::JobKind::Fuzz)),
        )
        .order(crate::schema::jobs::id.desc())
        .select(crate::queries::runs::JobRow::as_select())
        .load_up_to(connection, PROJECT_FUZZ_JOBS_MAX_NZ)
        .await
}

pub async fn list_enabled_target_fuzz_job_states(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    ref_name: &crate::types::GitRefName,
) -> Result<Vec<TargetJobStateRow>, crate::Error> {
    crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .inner_join(crate::schema::targets::table)
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::runs::ref_name.eq(ref_name))
                .and(crate::schema::jobs::kind.eq(crate::types::JobKind::Fuzz))
                .and(crate::schema::targets::enabled.eq(true)),
        )
        .order(crate::schema::jobs::id.desc())
        .select(TargetJobStateRow::as_select())
        .load_up_to(connection, PROJECT_FUZZ_JOBS_MAX_NZ)
        .await
}

pub async fn find_previous_fuzz_job(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    before_job_id: crate::types::JobId,
    target_id: Option<crate::types::TargetId>,
    job_name: &crate::types::JobName,
) -> Result<Option<crate::queries::runs::JobRow>, crate::Error> {
    let mut query = crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::jobs::kind.eq(crate::types::JobKind::Fuzz))
                .and(crate::schema::jobs::id.lt(before_job_id))
                .and(crate::schema::jobs::state.eq_any(COMPARABLE_FUZZ_JOB_STATES)),
        )
        .order(crate::schema::jobs::id.desc())
        .select(crate::queries::runs::JobRow::as_select())
        .into_boxed();
    query = match target_id {
        Some(tid) => query.filter(crate::schema::jobs::target_id.eq(Some(tid))),
        None => query.filter(crate::schema::jobs::name.eq(job_name)),
    };
    Ok(query.load_up_to(connection, nonzero_u16(1)).await?.into_iter().next())
}

pub async fn list_project_crash_artifacts(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<crate::queries::runs::JobArtifactRow>, crate::Error> {
    crate::schema::job_artifacts::table
        .inner_join(crate::schema::jobs::table.inner_join(crate::schema::runs::table))
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::Crash)),
        )
        .order(crate::schema::job_artifacts::id.desc())
        .select(crate::queries::runs::JobArtifactRow::as_select())
        .load_up_to(connection, PROJECT_CRASHES_MAX_NZ)
        .await
}

pub async fn list_unacknowledged_project_crash_artifacts(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<crate::Page<crate::queries::runs::JobArtifactRow>, crate::Error> {
    crate::schema::job_artifacts::table
        .inner_join(crate::schema::jobs::table.inner_join(crate::schema::runs::table))
        .filter(
            crate::schema::runs::project_id
                .eq(project_id)
                .and(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::Crash))
                .and(crate::schema::job_artifacts::acknowledged_at.is_null()),
        )
        .order(crate::schema::job_artifacts::id.desc())
        .select(crate::queries::runs::JobArtifactRow::as_select())
        .load_page(connection, PROJECT_CRASHES_MAX_NZ)
        .await
}

pub async fn get_artifact_project_and_job(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<
    Option<(
        crate::queries::runs::JobArtifactRow,
        crate::queries::runs::JobRow,
        crate::types::ProjectId,
    )>,
    crate::Error,
> {
    let artifact: Option<crate::queries::runs::JobArtifactRow> =
        crate::schema::job_artifacts::table
            .filter(
                crate::schema::job_artifacts::public_id
                    .eq(public_id)
                    .and(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::Crash)),
            )
            .select(crate::queries::runs::JobArtifactRow::as_select())
            .load_at_most_one(connection)
            .await?;
    let Some(artifact) = artifact else {
        return Ok(None);
    };
    let job: crate::queries::runs::JobRow = crate::schema::jobs::table
        .find(artifact.job_id)
        .select(crate::queries::runs::JobRow::as_select())
        .load_one(connection)
        .await?;
    let project_id: crate::types::ProjectId = crate::schema::runs::table
        .find(job.run_id)
        .select(crate::schema::runs::project_id)
        .load_one(connection)
        .await?;
    Ok(Some((artifact, job, project_id)))
}

pub async fn acknowledge_crashes_by_ids(
    connection: &mut crate::WriteConnection<'_>,
    ids: &[crate::types::JobArtifactId],
) -> Result<usize, crate::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    assert!(ids.len() <= usize::from(PROJECT_CRASHES_MAX));
    let now = connection.now();
    diesel::update(
        crate::schema::job_artifacts::table.filter(
            crate::schema::job_artifacts::id
                .eq_any(ids)
                .and(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::Crash))
                .and(crate::schema::job_artifacts::acknowledged_at.is_null()),
        ),
    )
    .set(crate::schema::job_artifacts::acknowledged_at.eq(Some(now)))
    .execute_at_most(connection, ids.len())
    .await
}

pub async fn list_job_log_chunks_for_fallback(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<Vec<JobLogChunkDataRow>, crate::Error> {
    let mut chunks = crate::schema::job_log_chunks::table
        .filter(crate::schema::job_log_chunks::job_id.eq(job_id))
        .order(crate::schema::job_log_chunks::seq.desc())
        .select(JobLogChunkDataRow::as_select())
        .load_up_to(connection, JOB_LOG_CHUNKS_FALLBACK_MAX_NZ)
        .await?;
    chunks.reverse();
    Ok(chunks)
}
