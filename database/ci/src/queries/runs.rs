use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LIST_RUNS_LIMIT_MAX: u16 = 100;
pub const JOBS_PER_RUN_MAX: u16 = 256;
pub const ARTIFACTS_PER_QUERY_MAX: u16 = 500;
pub const ARTIFACTS_PER_JOB_MAX: i64 = 64;
pub const ARTIFACT_PAYLOAD_BYTES_MAX: usize = 16_777_216;
pub const BATCH_TICK_LIMIT: u16 = 64;
pub const RETENTION_BATCH_MAX: u16 = 500;
pub const MUTATION_REPORT_JOBS_BATCH_MAX: u16 = JOBS_PER_RUN_MAX;
const MUTATION_REPORT_CHUNK_JOBS: u16 = 32;
pub const STOPPED_MUTATION_FLUSH_GRACE: time::Duration = time::Duration::seconds(120);

const _: () = assert!(ARTIFACTS_PER_JOB_MAX > 0);
const _: () = assert!(ARTIFACT_PAYLOAD_BYTES_MAX > 0);
const _: () = assert!(STOPPED_MUTATION_FLUSH_GRACE.whole_seconds() > 0);
const _: () = assert!(MUTATION_REPORT_JOBS_BATCH_MAX > 0);
const _: () = assert!(MUTATION_REPORT_CHUNK_JOBS > 0);

const fn nonzero_u16(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

const ARTIFACTS_PER_QUERY_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(ARTIFACTS_PER_QUERY_MAX);
const BATCH_TICK_LIMIT_NZ: std::num::NonZeroU16 = nonzero_u16(BATCH_TICK_LIMIT);
const RETENTION_BATCH_MAX_NZ: std::num::NonZeroU16 = nonzero_u16(RETENTION_BATCH_MAX);

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs)]
pub struct JobGroupRow {
    pub id: crate::types::JobId,
    pub target_id: Option<crate::types::TargetId>,
    pub name: crate::types::JobName,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelRunResult {
    Cancelled { run: Box<RunRow>, jobs: Vec<JobRow>, newly_cancelled: Vec<JobRow> },
    AlreadyTerminal(Box<RunRow>),
    NotFound,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::runs)]
pub struct RunRow {
    pub id: crate::types::RunId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub trigger_event: crate::types::RunTriggerEvent,
    pub ref_name: crate::types::GitRefName,
    pub head_sha: crate::types::Commit,
    pub base_sha: Option<crate::types::Commit>,
    pub pr_number: Option<crate::types::PositiveInteger>,
    pub pr_sender_is_bot: Option<bool>,
    pub pr_prior_human_push: Option<crate::types::Tautology>,
    pub actor: crate::types::GithubActor,
    pub priority: crate::types::ci::RunPriority,
    pub state: crate::types::RunState,
    pub cancel_reason: Option<crate::types::RunCancelReason>,
    pub version: crate::types::PositiveBigint,
    pub created_at: time::OffsetDateTime,
    pub started_at: Option<time::OffsetDateTime>,
    pub finished_at: Option<time::OffsetDateTime>,
    pub updated_at: time::OffsetDateTime,
    pub held_micros: crate::types::NonNegativeBigint,
    pub waiting_micros: crate::types::NonNegativeBigint,
    pub running_micros: crate::types::NonNegativeBigint,
    pub state_since: time::OffsetDateTime,
    pub released_at: Option<time::OffsetDateTime>,
    #[diesel(select_expression = database_schema::sql_functions::run_cause())]
    #[diesel(select_expression_type = database_schema::sql_functions::RunCause)]
    pub failure_cause: Option<crate::types::FailureCause>,
}

impl RunRow {
    #[must_use]
    pub fn activity(&self) -> crate::queries::ci_runs::RunActivity {
        crate::queries::ci_runs::RunActivity::from_columns(
            self.held_micros,
            self.waiting_micros,
            self.running_micros,
            self.state_since,
            self.released_at,
        )
    }

    #[must_use]
    pub const fn priority_reason(&self) -> crate::types::ci::RunPriorityReason {
        crate::types::ci::RunPriorityReason::for_run(
            self.trigger_event,
            self.priority,
            self.pr_sender_is_bot,
            self.pr_prior_human_push.is_some(),
        )
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::jobs)]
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
    pub replaced_by_run_id: Option<crate::types::RunId>,
    pub reused_from_run_id: Option<crate::types::RunId>,
    pub condition_skipped: Option<crate::types::Tautology>,
    pub attempt: crate::types::NonNegativeSmallint,
    pub max_attempts: crate::types::PositiveSmallint,
    pub retry_at: Option<time::OffsetDateTime>,
    pub lost_on_workers: Option<crate::types::ci::LostWorkers>,
    pub lost_lease_terminal: Option<crate::types::Tautology>,
    pub worker_id: Option<crate::types::WorkerId>,
    pub placement: Option<crate::types::NonEmptyText>,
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
    pub network_failure: Option<crate::types::Tautology>,
    pub failure_cause: Option<crate::types::FailureCause>,
    pub failure_line: Option<crate::types::NonEmptyText>,
}

impl JobRow {
    #[must_use]
    pub fn skip_reason(&self) -> Option<crate::queries::ci_runs::SkipReason> {
        self.condition_skipped?;
        assert_eq!(self.state, crate::types::JobState::Cancelled);
        Some(crate::queries::ci_runs::SkipReason::of(
            self.kind,
            &self.spec_json,
            self.replaced_by_run_id,
        ))
    }

    #[must_use]
    pub fn ended_by_lost_lease(&self) -> bool {
        self.state == crate::types::JobState::WorkerLost
            && (self.lost_lease_terminal.is_some() || self.summary_markdown.is_none())
    }

    pub fn to_wait_target(
        &self,
    ) -> Result<Option<crate::queries::ci_runs::JobWaitTarget>, crate::Error> {
        if self.state != crate::types::JobState::Queued {
            return Ok(None);
        }
        let raw_labels: Vec<String> = self.required_labels.iter().flatten().cloned().collect();
        let required_labels = crate::types::ci::Labels::parse(raw_labels).map_err(|error| {
            crate::Error::Query(diesel::result::Error::DeserializationError(
                format!("job {} has invalid required_labels: {error}", *self.id).into(),
            ))
        })?;
        let is_deploy = crate::queries::ci_runs::is_ci_toml_deploy_step(self.kind, &self.spec_json);
        Ok(Some(crate::queries::ci_runs::JobWaitTarget {
            id: self.id,
            kind: self.kind,
            state: self.state,
            required_arch: self.required_arch,
            required_labels,
            is_deploy,
            retry_at: self.retry_at,
            lost_on_workers: self.lost_on_workers.clone(),
        }))
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_artifacts)]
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
    let annotations_version = crate::types::NonNegativeBigint::try_from(0_i64)
        .unwrap_or_else(|_| unreachable!("0 is a non-negative bigint"));
    diesel::insert_into(crate::schema::runs::table)
        .values((
            crate::schema::runs::public_id.eq(public_id),
            crate::schema::runs::project_id.eq(input.project_id),
            crate::schema::runs::trigger_event.eq(input.trigger_event),
            crate::schema::runs::webhook_role.eq(Some(crate::types::WebhookRole::Independent)),
            crate::schema::runs::ref_name.eq(&input.ref_name),
            crate::schema::runs::head_sha.eq(input.head_sha),
            crate::schema::runs::base_sha.eq(input.base_sha),
            crate::schema::runs::pr_number.eq(input.pr_number),
            crate::schema::runs::actor.eq(&input.actor),
            crate::schema::runs::state.eq(crate::types::RunState::Pending),
            crate::schema::runs::cancel_reason.eq(Option::<crate::types::RunCancelReason>::None),
            crate::schema::runs::version.eq(version),
            crate::schema::runs::annotations_version.eq(annotations_version),
            crate::schema::runs::github_check_run_id
                .eq(Option::<crate::types::PositiveBigint>::None),
            crate::schema::runs::created_at.eq(now),
            crate::schema::runs::started_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::runs::finished_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::runs::updated_at.eq(now),
        ))
        .returning(RunRow::as_returning())
        .get_one(connection)
        .await
}

struct PreparedJobInsert<'a> {
    public_id: crate::types::Uuidv7,
    depends_on: Vec<Option<&'a str>>,
    required_labels: Vec<Option<&'a str>>,
}

pub async fn insert_jobs(
    connection: &mut crate::WriteConnection<'_>,
    inputs: &[NewJob],
) -> Result<Vec<JobRow>, crate::Error> {
    if inputs.is_empty() {
        return Ok(Vec::new());
    }
    assert!(
        inputs.len() <= usize::from(JOBS_PER_RUN_MAX),
        "insert_jobs exceeded JOBS_PER_RUN_MAX: {}",
        inputs.len(),
    );
    let now = connection.now();
    let zero_attempt = crate::types::NonNegativeSmallint::try_from(0_i16)
        .unwrap_or_else(|_| unreachable!("0 is non-negative"));
    let zero_lease = crate::types::NonNegativeBigint::try_from(0_i64)
        .unwrap_or_else(|_| unreachable!("0 is non-negative"));
    let empty_summary = serde_json::json!({});
    let prepared: Vec<PreparedJobInsert<'_>> = inputs
        .iter()
        .map(|input| PreparedJobInsert {
            public_id: crate::types::Uuidv7::new(now),
            depends_on: input.depends_on.iter().map(String::as_str).map(Some).collect(),
            required_labels: input.required_labels.iter().map(String::as_str).map(Some).collect(),
        })
        .collect();
    let rows: Vec<_> = inputs
        .iter()
        .zip(prepared.iter())
        .map(|(input, item)| {
            (
                crate::schema::jobs::public_id.eq(item.public_id),
                crate::schema::jobs::run_id.eq(input.run_id),
                crate::schema::jobs::target_id.eq(input.target_id),
                crate::schema::jobs::name.eq(&input.name),
                crate::schema::jobs::kind.eq(input.kind),
                crate::schema::jobs::depends_on.eq(&item.depends_on),
                crate::schema::jobs::required_arch.eq(input.required_arch),
                crate::schema::jobs::required_labels.eq(&item.required_labels),
                crate::schema::jobs::spec_json.eq(&input.spec_json),
                crate::schema::jobs::state.eq(crate::types::JobState::Queued),
                crate::schema::jobs::attempt.eq(zero_attempt),
                crate::schema::jobs::max_attempts.eq(input.max_attempts),
                crate::schema::jobs::worker_id.eq(Option::<crate::types::WorkerId>::None),
                crate::schema::jobs::lease_id.eq(zero_lease),
                crate::schema::jobs::lease_expires_at.eq(Option::<time::OffsetDateTime>::None),
                crate::schema::jobs::github_check_run_id
                    .eq(Option::<crate::types::PositiveBigint>::None),
                crate::schema::jobs::summary_markdown
                    .eq(Option::<crate::types::SummaryMarkdown>::None),
                crate::schema::jobs::summary_json.eq(&empty_summary),
                crate::schema::jobs::exit_code.eq(Option::<i32>::None),
                crate::schema::jobs::created_at.eq(now),
                crate::schema::jobs::started_at.eq(Option::<time::OffsetDateTime>::None),
                crate::schema::jobs::stopping_at.eq(Option::<time::OffsetDateTime>::None),
                crate::schema::jobs::finished_at.eq(Option::<time::OffsetDateTime>::None),
                crate::schema::jobs::updated_at.eq(now),
            )
        })
        .collect();
    let count =
        u16::try_from(rows.len()).unwrap_or_else(|_| unreachable!("checked <= JOBS_PER_RUN_MAX"));
    diesel::insert_into(crate::schema::jobs::table)
        .values(rows)
        .returning(JobRow::as_returning())
        .get_exact(connection, count)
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
    limit: std::num::NonZeroU16,
) -> Result<Vec<RunRow>, crate::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(LIST_RUNS_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    let mut query = crate::schema::runs::table
        .select(RunRow::as_select())
        .order(crate::schema::runs::id.desc())
        .into_boxed();
    if let Some(pid) = project_id {
        query = query.filter(crate::schema::runs::project_id.eq(pid));
    }
    if let Some(filter_state) = state {
        query = query.filter(crate::schema::runs::state.eq(filter_state));
    }
    query.load_up_to(connection, capped).await
}

pub async fn get_job_public_id(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
) -> Result<crate::types::Uuidv7, crate::Error> {
    crate::schema::jobs::table
        .find(job_id)
        .select(crate::schema::jobs::public_id)
        .load_one(connection)
        .await
}

pub async fn list_job_groups(
    connection: &mut crate::ReadConnection<'_>,
    job_ids: &[crate::types::JobId],
) -> Result<Vec<JobGroupRow>, crate::Error> {
    if job_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(job_ids.len() <= usize::from(RETENTION_BATCH_MAX));
    let count = u16::try_from(job_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by RETENTION_BATCH_MAX"));
    crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq_any(job_ids))
        .select(JobGroupRow::as_select())
        .load_at_most(connection, count)
        .await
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
) -> Result<CancelRunResult, crate::Error> {
    let now = connection.now();
    let existing = crate::schema::runs::table
        .filter(crate::schema::runs::public_id.eq(public_id))
        .select(RunRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(run) = existing else {
        return Ok(CancelRunResult::NotFound);
    };
    let updated_run = match run.state {
        crate::types::RunState::Held
        | crate::types::RunState::Pending
        | crate::types::RunState::Waiting
        | crate::types::RunState::Running => {
            let next_raw = (*run.version)
                .checked_add(1)
                .unwrap_or_else(|| unreachable!("run version will not overflow i64::MAX"));
            let next_version = crate::types::PositiveBigint::try_from(next_raw)
                .unwrap_or_else(|_| unreachable!("positive + 1 is positive"));
            diesel::update(
                crate::schema::runs::table.filter(
                    crate::schema::runs::id
                        .eq(run.id)
                        .and(crate::schema::runs::state.eq_any(crate::types::RunState::UNFINISHED))
                        .and(crate::schema::runs::version.eq(run.version)),
                ),
            )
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
        crate::types::RunState::Cancelled => {
            let jobs = crate::schema::jobs::table
                .filter(crate::schema::jobs::run_id.eq(run.id))
                .order(crate::schema::jobs::id.asc())
                .select(JobRow::as_select())
                .load_at_most(connection, JOBS_PER_RUN_MAX)
                .await?;
            return Ok(CancelRunResult::Cancelled {
                run: Box::new(run),
                jobs,
                newly_cancelled: Vec::new(),
            });
        },
        crate::types::RunState::Succeeded | crate::types::RunState::Failed => {
            return Ok(CancelRunResult::AlreadyTerminal(Box::new(run)));
        },
    };

    let active_states = [
        crate::types::JobState::Queued,
        crate::types::JobState::Leased,
        crate::types::JobState::Running,
        crate::types::JobState::Stopping,
    ];
    let newly_cancelled: Vec<JobRow> = diesel::update(
        crate::schema::jobs::table.filter(
            crate::schema::jobs::run_id
                .eq(updated_run.id)
                .and(crate::schema::jobs::state.eq_any(active_states)),
        ),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::JobState::Cancelled),
        crate::schema::jobs::retry_at.eq(None::<time::OffsetDateTime>),
        crate::schema::jobs::lease_expires_at.eq(Option::<time::OffsetDateTime>::None),
        crate::schema::jobs::finished_at.eq(Some(now)),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .returning(JobRow::as_returning())
    .get_at_most(connection, JOBS_PER_RUN_MAX)
    .await?;
    assert!(newly_cancelled.len() <= usize::from(JOBS_PER_RUN_MAX));

    let jobs = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(updated_run.id))
        .order(crate::schema::jobs::id.asc())
        .select(JobRow::as_select())
        .load_at_most(connection, JOBS_PER_RUN_MAX)
        .await?;

    Ok(CancelRunResult::Cancelled { run: Box::new(updated_run), jobs, newly_cancelled })
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RecordJobArtifactOutcome {
    Created(Box<JobArtifactRow>),
    AlreadyPresent(Box<JobArtifactRow>),
    StaleLease,
    Conflict,
    TooManyArtifacts,
    OutsideLeasedAttempt,
}

fn step_artifact_prefix(attempt: crate::types::NonNegativeSmallint) -> String {
    format!("step-artifacts/attempt-{}/", *attempt)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactWithPayload {
    pub job_public_id: crate::types::Uuidv7,
    pub artifact: JobArtifactRow,
    pub payload: Option<Vec<u8>>,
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

pub async fn record_job_artifact_for_lease(
    connection: &mut crate::WriteConnection<'_>,
    worker_id: crate::types::WorkerId,
    lease_id: crate::types::LeaseId,
    input: &NewJobArtifact,
    payload: Option<&[u8]>,
) -> Result<RecordJobArtifactOutcome, crate::Error> {
    assert!(input.metadata_json.is_object(), "artifact metadata_json must be a JSON object");
    if let Some(bytes) = payload {
        assert!(bytes.len() <= ARTIFACT_PAYLOAD_BYTES_MAX, "artifact payload exceeds max bytes");
        assert_eq!(
            i64::try_from(bytes.len()).ok(),
            Some(*input.size_bytes),
            "artifact payload length must match declared size_bytes",
        );
    }
    let now = connection.now();
    let cutoff = now
        .get()
        .checked_sub(STOPPED_MUTATION_FLUSH_GRACE)
        .unwrap_or_else(|| unreachable!("transaction timestamp - flush grace fits"));
    let active_states = [
        crate::types::JobState::Leased,
        crate::types::JobState::Running,
        crate::types::JobState::Stopping,
    ];
    let stopped_states = [crate::types::JobState::Preempted, crate::types::JobState::Cancelled];
    let base_filter = crate::schema::jobs::id
        .eq(input.job_id)
        .and(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .and(crate::schema::jobs::lease_id.eq(lease_id));
    let active_lease = crate::schema::jobs::state
        .eq_any(active_states)
        .and(crate::schema::jobs::lease_expires_at.gt(now));
    let fenced: Option<crate::types::NonNegativeSmallint> =
        if input.kind == crate::types::ArtifactKind::MutationReport {
            let stopped_mutation = crate::schema::jobs::kind
                .eq(crate::types::JobKind::Mutation)
                .and(crate::schema::jobs::state.eq_any(stopped_states))
                .and(crate::schema::jobs::finished_at.ge(cutoff));
            crate::schema::jobs::table
                .filter(base_filter)
                .filter(active_lease.or(stopped_mutation))
                .select(crate::schema::jobs::attempt)
                .for_update()
                .load_at_most_one(connection)
                .await?
        } else {
            crate::schema::jobs::table
                .filter(base_filter)
                .filter(active_lease)
                .select(crate::schema::jobs::attempt)
                .for_update()
                .load_at_most_one(connection)
                .await?
        };
    let Some(attempt) = fenced else {
        return Ok(RecordJobArtifactOutcome::StaleLease);
    };
    assert!(*attempt > 0, "a leased job has started at least one attempt");
    let step_prefix = (input.kind == crate::types::ArtifactKind::StepArtifact)
        .then(|| step_artifact_prefix(attempt));
    if let Some(prefix) = &step_prefix {
        assert!(payload.is_some(), "a step artifact always stores its payload");
        if !input.relative_path.starts_with(prefix) {
            return Ok(RecordJobArtifactOutcome::OutsideLeasedAttempt);
        }
    }

    let existing: Option<JobArtifactRow> = crate::schema::job_artifacts::table
        .filter(crate::schema::job_artifacts::job_id.eq(input.job_id))
        .filter(crate::schema::job_artifacts::relative_path.eq(&input.relative_path))
        .select(JobArtifactRow::as_select())
        .load_at_most_one(connection)
        .await?;
    if let Some(existing) = existing {
        let existing_payload_id: Option<crate::types::JobArtifactId> =
            crate::schema::job_artifact_payloads::table
                .filter(crate::schema::job_artifact_payloads::artifact_id.eq(existing.id))
                .select(crate::schema::job_artifact_payloads::artifact_id)
                .load_at_most_one(connection)
                .await?;
        let existing_has_payload = existing_payload_id.is_some();
        if existing.kind == input.kind
            && existing.size_bytes == input.size_bytes
            && existing.sha256 == input.sha256
            && existing_has_payload == payload.is_some()
        {
            return Ok(RecordJobArtifactOutcome::AlreadyPresent(Box::new(existing)));
        }
        return Ok(RecordJobArtifactOutcome::Conflict);
    }

    let of_the_job = crate::schema::job_artifacts::table
        .filter(crate::schema::job_artifacts::job_id.eq(input.job_id));
    let existing_count: i64 = match &step_prefix {
        Some(prefix) => {
            of_the_job
                .filter(
                    crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::StepArtifact),
                )
                .filter(database_schema::sql_functions::artifact_path_starts_with(
                    crate::schema::job_artifacts::relative_path,
                    prefix,
                ))
                .count()
                .load_one(connection)
                .await?
        },
        None => {
            of_the_job
                .filter(
                    crate::schema::job_artifacts::kind.ne(crate::types::ArtifactKind::StepArtifact),
                )
                .count()
                .load_one(connection)
                .await?
        },
    };
    if existing_count >= ARTIFACTS_PER_JOB_MAX {
        return Ok(RecordJobArtifactOutcome::TooManyArtifacts);
    }

    let created = insert_job_artifact(connection, input).await?;
    if let Some(content) = payload {
        diesel::insert_into(crate::schema::job_artifact_payloads::table)
            .values((
                crate::schema::job_artifact_payloads::artifact_id.eq(created.id),
                crate::schema::job_artifact_payloads::content.eq(content),
            ))
            .execute_one(connection)
            .await?;
    }
    Ok(RecordJobArtifactOutcome::Created(Box::new(created)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListUpstreamStepArtifactsOutcome {
    Listed { job_name: crate::types::JobName, artifacts: Vec<JobArtifactRow> },
    StaleLease,
    NotInDependsOn,
    UpstreamJobNotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetUpstreamStepArtifactPayloadOutcome {
    Found {
        job_name: crate::types::JobName,
        artifact: Box<JobArtifactRow>,
        payload: Option<Vec<u8>>,
    },
    StaleLease,
    NotFound,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct LeaseJobContextRow {
    run_id: crate::types::RunId,
    depends_on: Vec<Option<String>>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct UpstreamJobRow {
    id: crate::types::JobId,
    name: crate::types::JobName,
    attempt: crate::types::NonNegativeSmallint,
}

async fn leased_job_context(
    connection: &mut crate::ReadConnection<'_>,
    worker_id: crate::types::WorkerId,
    lease_id: crate::types::LeaseId,
    job_id: crate::types::JobId,
) -> Result<Option<LeaseJobContextRow>, crate::Error> {
    let now = connection.now();
    crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(job_id))
        .filter(crate::schema::jobs::worker_id.eq(Some(worker_id)))
        .filter(crate::schema::jobs::lease_id.eq(lease_id))
        .filter(crate::schema::jobs::state.eq_any([
            crate::types::JobState::Leased,
            crate::types::JobState::Running,
            crate::types::JobState::Stopping,
        ]))
        .filter(crate::schema::jobs::lease_expires_at.gt(now))
        .select(LeaseJobContextRow::as_select())
        .load_at_most_one(connection)
        .await
}

impl LeaseJobContextRow {
    fn depends_on(&self, name: &crate::types::JobName) -> bool {
        self.depends_on.iter().flatten().any(|dependency| dependency == name.as_str())
    }
}

pub async fn list_upstream_step_artifacts_for_lease(
    connection: &mut crate::ReadConnection<'_>,
    worker_id: crate::types::WorkerId,
    lease_id: crate::types::LeaseId,
    job_id: crate::types::JobId,
    upstream_job_name: &crate::types::JobName,
) -> Result<ListUpstreamStepArtifactsOutcome, crate::Error> {
    let current = leased_job_context(connection, worker_id, lease_id, job_id).await?;
    let Some(current) = current else {
        return Ok(ListUpstreamStepArtifactsOutcome::StaleLease);
    };
    if !current.depends_on(upstream_job_name) {
        return Ok(ListUpstreamStepArtifactsOutcome::NotInDependsOn);
    }
    let upstream: Option<UpstreamJobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::run_id.eq(current.run_id))
        .filter(crate::schema::jobs::name.eq(upstream_job_name))
        .select(UpstreamJobRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(upstream) = upstream else {
        return Ok(ListUpstreamStepArtifactsOutcome::UpstreamJobNotFound);
    };
    let artifacts = crate::schema::job_artifacts::table
        .filter(crate::schema::job_artifacts::job_id.eq(upstream.id))
        .filter(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::StepArtifact))
        .filter(database_schema::sql_functions::artifact_path_starts_with(
            crate::schema::job_artifacts::relative_path,
            step_artifact_prefix(upstream.attempt),
        ))
        .order(crate::schema::job_artifacts::id.asc())
        .select(JobArtifactRow::as_select())
        .load_up_to(connection, ARTIFACTS_PER_QUERY_MAX_NZ)
        .await?;
    Ok(ListUpstreamStepArtifactsOutcome::Listed { job_name: upstream.name, artifacts })
}

pub async fn get_upstream_step_artifact_payload_for_lease(
    connection: &mut crate::ReadConnection<'_>,
    worker_id: crate::types::WorkerId,
    lease_id: crate::types::LeaseId,
    job_id: crate::types::JobId,
    artifact_public_id: crate::types::Uuidv7,
) -> Result<GetUpstreamStepArtifactPayloadOutcome, crate::Error> {
    let current = leased_job_context(connection, worker_id, lease_id, job_id).await?;
    let Some(current) = current else {
        return Ok(GetUpstreamStepArtifactPayloadOutcome::StaleLease);
    };
    let artifact: Option<JobArtifactRow> = crate::schema::job_artifacts::table
        .filter(crate::schema::job_artifacts::public_id.eq(artifact_public_id))
        .filter(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::StepArtifact))
        .select(JobArtifactRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(artifact) = artifact else {
        return Ok(GetUpstreamStepArtifactPayloadOutcome::NotFound);
    };
    let upstream: Option<UpstreamJobRow> = crate::schema::jobs::table
        .filter(crate::schema::jobs::id.eq(artifact.job_id))
        .filter(crate::schema::jobs::run_id.eq(current.run_id))
        .select(UpstreamJobRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(upstream) = upstream else {
        return Ok(GetUpstreamStepArtifactPayloadOutcome::NotFound);
    };
    if !current.depends_on(&upstream.name)
        || !artifact.relative_path.starts_with(&step_artifact_prefix(upstream.attempt))
    {
        return Ok(GetUpstreamStepArtifactPayloadOutcome::NotFound);
    }
    let payload = artifact_payload(connection, &artifact).await?;
    Ok(GetUpstreamStepArtifactPayloadOutcome::Found {
        job_name: upstream.name,
        artifact: Box::new(artifact),
        payload,
    })
}

pub async fn get_artifact_with_payload(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<ArtifactWithPayload>, crate::Error> {
    let artifact: Option<JobArtifactRow> = crate::schema::job_artifacts::table
        .filter(crate::schema::job_artifacts::public_id.eq(public_id))
        .select(JobArtifactRow::as_select())
        .load_at_most_one(connection)
        .await?;
    let Some(artifact) = artifact else {
        return Ok(None);
    };
    let job_public_id = get_job_public_id(connection, artifact.job_id).await?;
    let payload = artifact_payload(connection, &artifact).await?;
    Ok(Some(ArtifactWithPayload { job_public_id, artifact, payload }))
}

pub async fn artifact_payload(
    connection: &mut crate::ReadConnection<'_>,
    artifact: &JobArtifactRow,
) -> Result<Option<Vec<u8>>, crate::Error> {
    let payload: Option<Vec<u8>> = crate::schema::job_artifact_payloads::table
        .filter(crate::schema::job_artifact_payloads::artifact_id.eq(artifact.id))
        .select(crate::schema::job_artifact_payloads::content)
        .load_at_most_one(connection)
        .await?;
    if let Some(bytes) = payload.as_ref() {
        let len_i64 = i64::try_from(bytes.len()).ok();
        if bytes.len() > ARTIFACT_PAYLOAD_BYTES_MAX || len_i64 != Some(*artifact.size_bytes) {
            return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                format!(
                    "artifact {} payload length {} disagrees with size_bytes {}",
                    *artifact.id,
                    bytes.len(),
                    *artifact.size_bytes,
                )
                .into(),
            )));
        }
    }
    Ok(payload)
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
        .into_boxed();
    if let Some(filter_kind) = kind {
        query = query.filter(crate::schema::job_artifacts::kind.eq(filter_kind));
    }
    if unacknowledged_only {
        query = query.filter(crate::schema::job_artifacts::acknowledged_at.is_null());
    }
    query.load_up_to(connection, ARTIFACTS_PER_QUERY_MAX_NZ).await
}

async fn mark_crash_acknowledged(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<JobArtifactRow>, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::job_artifacts::table.filter(
            crate::schema::job_artifacts::public_id
                .eq(public_id)
                .and(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::Crash))
                .and(crate::schema::job_artifacts::acknowledged_at.is_null()),
        ),
    )
    .set(crate::schema::job_artifacts::acknowledged_at.eq(Some(now)))
    .returning(JobArtifactRow::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn acknowledge_new_crash(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<crate::types::RunId>, crate::Error> {
    let Some(artifact) = mark_crash_acknowledged(connection, public_id).await? else {
        return Ok(None);
    };
    crate::schema::jobs::table
        .find(artifact.job_id)
        .select(crate::schema::jobs::run_id)
        .load_one(connection)
        .await
        .map(Some)
}

pub async fn acknowledge_crash(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<JobArtifactRow>, crate::Error> {
    let updated = mark_crash_acknowledged(connection, public_id).await?;
    if let Some(row) = updated {
        return Ok(Some(row));
    }
    crate::schema::job_artifacts::table
        .filter(
            crate::schema::job_artifacts::public_id
                .eq(public_id)
                .and(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::Crash)),
        )
        .select(JobArtifactRow::as_select())
        .load_at_most_one(connection)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreemptedJob {
    pub run_id: crate::types::RunId,
    pub name: crate::types::JobName,
    pub worker_id: crate::types::WorkerId,
    pub started_at: time::OffsetDateTime,
    pub finished_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchTickSummary {
    pub moved_to_stopping: usize,
    pub preempted: usize,
    pub preempted_jobs: Vec<PreemptedJob>,
    pub concluded_run_ids: Vec<crate::types::RunId>,
}

pub(super) async fn transition_running_job_to_stopping(
    connection: &mut crate::WriteConnection<'_>,
    job_id: crate::types::JobId,
    lease_id: crate::types::LeaseId,
    current_expiry: time::OffsetDateTime,
    grace: time::Duration,
) -> Result<bool, crate::Error> {
    assert!(grace.is_positive(), "grace period must be positive");
    let now = connection.now();
    let min_expiry = now
        .get()
        .checked_add(grace)
        .unwrap_or_else(|| unreachable!("transaction timestamp + grace fits"));
    let next_expiry = current_expiry.max(min_expiry);
    assert!(next_expiry >= current_expiry);
    assert!(next_expiry > now.get());
    diesel::update(
        crate::schema::jobs::table.filter(
            crate::schema::jobs::id
                .eq(job_id)
                .and(crate::schema::jobs::lease_id.eq(lease_id))
                .and(crate::schema::jobs::state.eq(crate::types::JobState::Running)),
        ),
    )
    .set((
        crate::schema::jobs::state.eq(crate::types::JobState::Stopping),
        crate::schema::jobs::stopping_at.eq(Some(now)),
        crate::schema::jobs::lease_expires_at.eq(Some(next_expiry)),
        crate::schema::jobs::updated_at.eq(now),
    ))
    .execute_at_most_one(connection)
    .await
}

pub async fn tick_expired_batch_jobs(
    connection: &mut crate::WriteConnection<'_>,
    grace_period: std::time::Duration,
) -> Result<BatchTickSummary, crate::Error> {
    assert!(!grace_period.is_zero(), "grace_period must be positive");
    let grace = time::Duration::try_from(grace_period)
        .unwrap_or_else(|_| unreachable!("bounded grace_period fits in time::Duration"));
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
        .select(JobRow::as_select())
        .load_up_to(connection, BATCH_TICK_LIMIT_NZ)
        .await?;

    let mut moved_to_stopping = 0_usize;
    let mut preempted = 0_usize;
    let mut preempted_jobs = Vec::new();
    let mut preempted_run_ids = std::collections::BTreeSet::new();

    for job in expired {
        match job.state {
            crate::types::JobState::Running => {
                let lease_id =
                    crate::types::LeaseId::try_from(*job.lease_id).unwrap_or_else(|_| {
                        unreachable!("jobs_state guarantees running jobs have lease_id > 0")
                    });
                let Some(current_expiry) = job.lease_expires_at else {
                    unreachable!("jobs_state guarantees running jobs have lease_expires_at");
                };
                assert!(current_expiry <= now.get());
                if transition_running_job_to_stopping(
                    connection,
                    job.id,
                    lease_id,
                    current_expiry,
                    grace,
                )
                .await?
                {
                    moved_to_stopping = moved_to_stopping.saturating_add(1);
                }
            },
            crate::types::JobState::Stopping => {
                let summary =
                    crate::queries::ci_runs::lost_batch_summary(connection, job.worker_id).await?;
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
                    crate::schema::jobs::failure_cause
                        .eq(Some(crate::types::FailureCause::Infrastructure)),
                    crate::schema::jobs::summary_markdown.eq(Some(summary)),
                    crate::schema::jobs::lease_expires_at.eq(Option::<time::OffsetDateTime>::None),
                    crate::schema::jobs::finished_at.eq(Some(now)),
                    crate::schema::jobs::updated_at.eq(now),
                ))
                .execute_at_most(connection, 1)
                .await?;
                if updated > 0 {
                    let Some(worker_id) = job.worker_id else {
                        return Err(crate::Error::Query(
                            diesel::result::Error::DeserializationError(
                                format!("stopping job {} missing worker_id", *job.id).into(),
                            ),
                        ));
                    };
                    let Some(started_at) = job.started_at else {
                        return Err(crate::Error::Query(
                            diesel::result::Error::DeserializationError(
                                format!("stopping job {} missing started_at", *job.id).into(),
                            ),
                        ));
                    };
                    preempted_run_ids.insert(job.run_id);
                    preempted_jobs.push(PreemptedJob {
                        run_id: job.run_id,
                        name: job.name,
                        worker_id,
                        started_at,
                        finished_at: now.get(),
                    });
                }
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

    let non_terminal_states = [
        crate::types::JobState::Queued,
        crate::types::JobState::Leased,
        crate::types::JobState::Running,
        crate::types::JobState::Stopping,
    ];
    let mut concluded_run_ids = Vec::new();
    for run_id in preempted_run_ids {
        let remaining: Option<crate::types::JobId> = crate::schema::jobs::table
            .filter(
                crate::schema::jobs::run_id
                    .eq(run_id)
                    .and(crate::schema::jobs::state.eq_any(non_terminal_states)),
            )
            .select(crate::schema::jobs::id)
            .load_up_to(connection, nonzero_u16(1))
            .await?
            .into_iter()
            .next();
        if remaining.is_some() {
            continue;
        }
        let Some(run) = crate::schema::runs::table
            .find(run_id)
            .select(RunRow::as_select())
            .load_at_most_one(connection)
            .await?
        else {
            continue;
        };
        if run.state.is_started() {
            let next_raw = (*run.version)
                .checked_add(1)
                .unwrap_or_else(|| unreachable!("run version will not overflow i64::MAX"));
            let next_version = crate::types::PositiveBigint::try_from(next_raw)
                .unwrap_or_else(|_| unreachable!("positive + 1 is positive"));
            let updated = diesel::update(
                crate::schema::runs::table.filter(
                    crate::schema::runs::id
                        .eq(run.id)
                        .and(crate::schema::runs::state.eq(run.state))
                        .and(crate::schema::runs::version.eq(run.version)),
                ),
            )
            .set((
                crate::schema::runs::state.eq(crate::types::RunState::Failed),
                crate::schema::runs::version.eq(next_version),
                crate::schema::runs::finished_at.eq(Some(now)),
                crate::schema::runs::updated_at.eq(now),
            ))
            .execute_at_most(connection, 1)
            .await?;
            if updated > 0 {
                concluded_run_ids.push(run.id);
            }
        }
    }

    assert_eq!(preempted, preempted_jobs.len());
    Ok(BatchTickSummary { moved_to_stopping, preempted, preempted_jobs, concluded_run_ids })
}

pub async fn list_retention_artifacts(
    connection: &mut crate::WriteConnection<'_>,
) -> Result<Vec<JobArtifactRow>, crate::Error> {
    crate::schema::job_artifacts::table
        .filter(
            crate::schema::job_artifacts::kind
                .eq(crate::types::ArtifactKind::MutationReport)
                .or(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::JunitReport))
                .or(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::StepArtifact))
                .or(crate::schema::job_artifacts::kind
                    .eq(crate::types::ArtifactKind::Crash)
                    .and(crate::schema::job_artifacts::acknowledged_at.is_not_null())),
        )
        .order((
            crate::schema::job_artifacts::created_at.asc(),
            crate::schema::job_artifacts::id.asc(),
        ))
        .select(JobArtifactRow::as_select())
        .load_up_to(connection, RETENTION_BATCH_MAX_NZ)
        .await
}

type ProtectedArtifactBytesSum = database_schema::sql_functions::sum_non_negative_bigint<
    crate::schema::job_artifacts::size_bytes,
>;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_artifacts)]
struct ProtectedArtifactBytesRow {
    #[diesel(
        select_expression = database_schema::sql_functions::sum_non_negative_bigint(
            crate::schema::job_artifacts::size_bytes
        )
    )]
    #[diesel(select_expression_type = ProtectedArtifactBytesSum)]
    total_bytes: Option<diesel::pg::data_types::PgNumeric>,
}

fn pg_numeric_to_u64_saturating(value: diesel::pg::data_types::PgNumeric) -> u64 {
    const BASE: u64 = 10_000;
    match value {
        diesel::pg::data_types::PgNumeric::Positive { weight, scale, digits } => {
            assert_eq!(scale, 0, "SUM(non_negative_bigint) has zero fractional scale");
            if digits.is_empty() {
                return 0;
            }
            let Ok(weight_usize) = usize::try_from(weight) else {
                unreachable!("integer SUM(non_negative_bigint) has non-negative weight: {weight}");
            };
            let group_count = weight_usize.checked_add(1).unwrap_or_else(|| unreachable!());
            assert!(
                digits.len() <= group_count,
                "integer SUM(non_negative_bigint) has no fractional groups"
            );
            let mut total = 0_u64;
            for digit in &digits {
                let group = u64::try_from(*digit)
                    .unwrap_or_else(|_| unreachable!("PgNumeric digit is non-negative: {digit}"));
                assert!(group < BASE, "PgNumeric digit is base 10000: {group}");
                total = total.saturating_mul(BASE).saturating_add(group);
            }
            for _ in 0..(group_count - digits.len()) {
                if total == 0 || total == u64::MAX {
                    break;
                }
                total = total.saturating_mul(BASE);
            }
            total
        },
        diesel::pg::data_types::PgNumeric::Negative { .. }
        | diesel::pg::data_types::PgNumeric::NaN => {
            unreachable!("SUM(non_negative_bigint) is never negative or NaN")
        },
    }
}

pub async fn sum_protected_artifact_bytes(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<u64, crate::Error> {
    let row: ProtectedArtifactBytesRow = crate::schema::job_artifacts::table
        .filter(
            crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::CorpusSummary).or(
                crate::schema::job_artifacts::kind
                    .eq(crate::types::ArtifactKind::Crash)
                    .and(crate::schema::job_artifacts::acknowledged_at.is_null()),
            ),
        )
        .select(ProtectedArtifactBytesRow::as_select())
        .load_one(connection)
        .await?;
    Ok(row.total_bytes.map_or(0, pg_numeric_to_u64_saturating))
}

pub async fn delete_artifacts_by_ids(
    connection: &mut crate::WriteConnection<'_>,
    ids: &[crate::types::JobArtifactId],
) -> Result<usize, crate::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    assert!(ids.len() <= usize::from(RETENTION_BATCH_MAX));
    diesel::delete(
        crate::schema::job_artifacts::table.filter(crate::schema::job_artifacts::id.eq_any(ids)),
    )
    .execute_at_most(connection, ids.len())
    .await
}

#[derive(Debug, Clone, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_artifacts)]
pub struct MutationReportPayloadRow {
    pub job_id: crate::types::JobId,
    #[diesel(select_expression = crate::schema::job_artifact_payloads::content)]
    #[diesel(select_expression_type = crate::schema::job_artifact_payloads::content)]
    pub content: Vec<u8>,
}

pub async fn list_mutation_report_payloads(
    connection: &mut crate::ReadConnection<'_>,
    reports: &[(crate::types::JobId, crate::types::ArtifactRelativePath)],
) -> Result<Vec<MutationReportPayloadRow>, crate::Error> {
    assert!(reports.len() <= usize::from(MUTATION_REPORT_JOBS_BATCH_MAX));
    let mut rows = Vec::with_capacity(reports.len());
    for chunk in reports.chunks(usize::from(MUTATION_REPORT_CHUNK_JOBS)) {
        let mut query = crate::schema::job_artifacts::table
            .inner_join(crate::schema::job_artifact_payloads::table)
            .into_boxed();
        for (job_id, path) in chunk {
            query = query.or_filter(
                crate::schema::job_artifacts::job_id
                    .eq(job_id)
                    .and(crate::schema::job_artifacts::relative_path.eq(path)),
            );
        }
        let mut batch: Vec<MutationReportPayloadRow> = query
            .filter(
                crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::MutationReport),
            )
            .select(MutationReportPayloadRow::as_select())
            .load_up_to(connection, nonzero_u16(MUTATION_REPORT_CHUNK_JOBS))
            .await?;
        assert!(batch.len() <= chunk.len());
        rows.append(&mut batch);
    }
    Ok(rows)
}

pub async fn mutation_report_payload(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    path: &crate::types::ArtifactRelativePath,
) -> Result<Option<Vec<u8>>, crate::Error> {
    crate::schema::job_artifacts::table
        .inner_join(crate::schema::job_artifact_payloads::table)
        .filter(crate::schema::job_artifacts::job_id.eq(job_id))
        .filter(crate::schema::job_artifacts::relative_path.eq(path))
        .filter(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::MutationReport))
        .select(crate::schema::job_artifact_payloads::content)
        .load_at_most_one(connection)
        .await
}

pub async fn mutation_report_payload_if_within(
    connection: &mut crate::ReadConnection<'_>,
    job_id: crate::types::JobId,
    path: &crate::types::ArtifactRelativePath,
    max_bytes: crate::types::NonNegativeBigint,
) -> Result<Option<Vec<u8>>, crate::Error> {
    assert!(*max_bytes > 0);
    crate::schema::job_artifacts::table
        .inner_join(crate::schema::job_artifact_payloads::table)
        .filter(crate::schema::job_artifacts::job_id.eq(job_id))
        .filter(crate::schema::job_artifacts::relative_path.eq(path))
        .filter(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::MutationReport))
        .filter(crate::schema::job_artifacts::size_bytes.le(max_bytes))
        .select(crate::schema::job_artifact_payloads::content)
        .load_at_most_one(connection)
        .await
}

#[derive(Debug, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
pub struct TargetOutcome {
    pub run_id: crate::types::RunId,
    pub state: crate::types::JobState,
    #[diesel(select_expression = crate::schema::runs::public_id)]
    pub run_public_id: crate::types::Uuidv7,
    #[diesel(select_expression = crate::schema::runs::head_sha)]
    pub head_sha: crate::types::Commit,
}

pub async fn has_crash_artifact(
    connection: &mut crate::ReadConnection<'_>,
    target_id: crate::types::TargetId,
    run_ids: &[crate::types::RunId],
) -> Result<bool, crate::Error> {
    let crashes = crate::schema::job_artifacts::table
        .inner_join(crate::schema::jobs::table)
        .filter(crate::schema::jobs::target_id.eq(target_id))
        .filter(crate::schema::jobs::run_id.eq_any(run_ids))
        .filter(crate::schema::job_artifacts::kind.eq(crate::types::ArtifactKind::Crash));
    diesel::select(diesel::dsl::exists(crashes)).load_one(connection).await
}

pub async fn recent_target_runs(
    connection: &mut crate::ReadConnection<'_>,
    target_id: crate::types::TargetId,
    limit: std::num::NonZeroU16,
) -> Result<Vec<TargetOutcome>, crate::Error> {
    crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .filter(crate::schema::jobs::target_id.eq(target_id))
        .filter(crate::schema::runs::finished_at.is_not_null())
        .filter(crate::schema::jobs::finished_at.is_not_null())
        .distinct_on(crate::schema::jobs::run_id)
        .order((
            crate::schema::jobs::run_id.desc(),
            crate::schema::jobs::state.eq(crate::types::JobState::Failed).asc(),
        ))
        .select(TargetOutcome::as_select())
        .load_up_to(connection, limit)
        .await
}

type MutationReportEligibleFilter = diesel::dsl::Or<
    diesel::dsl::EqAny<crate::schema::jobs::state, [crate::types::JobState; 2]>,
    diesel::dsl::And<
        diesel::dsl::EqAny<crate::schema::jobs::state, [crate::types::JobState; 2]>,
        diesel::dsl::IsNotNull<
            database_schema::sql_functions::jsonb_extract_path_text<
                crate::schema::jobs::summary_json,
                &'static str,
            >,
        >,
    >,
>;

fn mutation_report_eligible_filter() -> MutationReportEligibleFilter {
    let stopped_with_report = crate::schema::jobs::state
        .eq_any([crate::types::JobState::Preempted, crate::types::JobState::Cancelled])
        .and(
            database_schema::sql_functions::jsonb_extract_path_text(
                crate::schema::jobs::summary_json,
                "report_path",
            )
            .is_not_null(),
        );
    crate::schema::jobs::state
        .eq_any([crate::types::JobState::Succeeded, crate::types::JobState::Incomplete])
        .or(stopped_with_report)
}

pub async fn latest_mutation_jobs(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<JobRow>, crate::Error> {
    let fallback_name =
        diesel::dsl::case_when(crate::schema::jobs::target_id.is_null(), crate::schema::jobs::name);
    crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::Mutation))
        .filter(mutation_report_eligible_filter())
        .filter(crate::schema::runs::trigger_event.ne(crate::types::RunTriggerEvent::PullRequest))
        .distinct_on((crate::schema::jobs::target_id, fallback_name))
        .order((
            crate::schema::jobs::target_id.asc(),
            fallback_name.asc(),
            crate::schema::jobs::run_id.desc(),
            crate::schema::jobs::id.desc(),
        ))
        .select(JobRow::as_select())
        .load_page(connection, nonzero_u16(JOBS_PER_RUN_MAX))
        .await
        .map(crate::Page::into_rows)
}

pub async fn latest_completed_mutation_jobs(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<crate::Page<JobRow>, crate::Error> {
    mutation_jobs_by_state(connection, project_id, &[crate::types::JobState::Succeeded]).await
}

pub async fn completed_mutation_jobs_in_window(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    window_start: time::OffsetDateTime,
    window_end: time::OffsetDateTime,
) -> Result<Vec<JobRow>, crate::Error> {
    assert!(window_end >= window_start);
    crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::Mutation))
        .filter(crate::schema::jobs::state.eq(crate::types::JobState::Succeeded))
        .filter(crate::schema::runs::trigger_event.ne(crate::types::RunTriggerEvent::PullRequest))
        .filter(crate::schema::runs::created_at.ge(window_start))
        .filter(crate::schema::jobs::finished_at.le(window_end))
        .order((crate::schema::jobs::run_id.desc(), crate::schema::jobs::id.desc()))
        .select(JobRow::as_select())
        .load_up_to(connection, nonzero_u16(JOBS_PER_RUN_MAX))
        .await
}

async fn mutation_jobs_by_state(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    states: &[crate::types::JobState],
) -> Result<crate::Page<JobRow>, crate::Error> {
    let fallback_name =
        diesel::dsl::case_when(crate::schema::jobs::target_id.is_null(), crate::schema::jobs::name);
    crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::Mutation))
        .filter(crate::schema::jobs::state.eq_any(states))
        .filter(crate::schema::runs::trigger_event.ne(crate::types::RunTriggerEvent::PullRequest))
        .distinct_on((crate::schema::jobs::target_id, fallback_name))
        .order((
            crate::schema::jobs::target_id.asc(),
            fallback_name.asc(),
            crate::schema::jobs::run_id.desc(),
            crate::schema::jobs::id.desc(),
        ))
        .select(JobRow::as_select())
        .load_page(connection, nonzero_u16(JOBS_PER_RUN_MAX))
        .await
}

pub async fn previous_mutation_job(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    job: &JobRow,
) -> Result<Option<JobRow>, crate::Error> {
    let query = crate::schema::jobs::table
        .inner_join(crate::schema::runs::table)
        .filter(crate::schema::runs::project_id.eq(project_id))
        .filter(crate::schema::jobs::run_id.lt(job.run_id))
        .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::Mutation))
        .filter(mutation_report_eligible_filter())
        .order((crate::schema::jobs::run_id.desc(), crate::schema::jobs::id.desc()))
        .select(JobRow::as_select())
        .into_boxed();
    let query = match job.target_id {
        Some(target) => query.filter(crate::schema::jobs::target_id.eq(Some(target))),
        None => query
            .filter(crate::schema::jobs::target_id.is_null())
            .filter(crate::schema::jobs::name.eq(&job.name)),
    };
    let shard = crate::types::MutationShard::from_spec_json(&job.spec_json);
    let query = match shard {
        Some(shard) => query
            .filter(
                database_schema::sql_functions::jsonb_extract_path_text(
                    crate::schema::jobs::spec_json,
                    "shard_index",
                )
                .eq(Some(shard.index().get().to_string())),
            )
            .filter(
                database_schema::sql_functions::jsonb_extract_path_text(
                    crate::schema::jobs::spec_json,
                    "shard_count",
                )
                .eq(Some(shard.count().get().to_string())),
            ),
        None => query
            .filter(
                database_schema::sql_functions::jsonb_extract_path_text(
                    crate::schema::jobs::spec_json,
                    "shard_index",
                )
                .is_null(),
            )
            .filter(
                database_schema::sql_functions::jsonb_extract_path_text(
                    crate::schema::jobs::spec_json,
                    "shard_count",
                )
                .is_null(),
            ),
    };
    Ok(query.load_up_to(connection, nonzero_u16(1)).await?.pop())
}

#[cfg(test)]
mod tests {
    #[test]
    fn pg_numeric_to_u64_saturating_decodes_zero_multi_group_trailing_zeros_and_overflow() {
        let positive = |weight, digits| diesel::pg::data_types::PgNumeric::Positive {
            weight,
            scale: 0,
            digits,
        };
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(0, vec![])), 0);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(0, vec![42])), 42);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(1, vec![1])), 10_000);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(2, vec![1])), 100_000_000);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(1, vec![1, 23])), 10_023);
        assert_eq!(
            super::pg_numeric_to_u64_saturating(positive(4, vec![1844, 6744, 737, 955, 1614])),
            u64::MAX - 1
        );
        assert_eq!(
            super::pg_numeric_to_u64_saturating(positive(4, vec![1844, 6744, 737, 955, 1615])),
            u64::MAX
        );
        assert_eq!(
            super::pg_numeric_to_u64_saturating(positive(4, vec![1844, 6744, 737, 955, 1616])),
            u64::MAX
        );
        assert_eq!(
            super::pg_numeric_to_u64_saturating(positive(4, vec![1])),
            10_000_000_000_000_000
        );
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(5, vec![1])), u64::MAX);
        assert_eq!(super::pg_numeric_to_u64_saturating(positive(100, vec![1])), u64::MAX);
    }

    #[test]
    #[should_panic = "SUM(non_negative_bigint) is never negative or NaN"]
    fn pg_numeric_to_u64_saturating_rejects_negative() {
        let _ = super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Negative {
            weight: 0,
            scale: 0,
            digits: vec![1],
        });
    }

    #[test]
    #[should_panic = "SUM(non_negative_bigint) is never negative or NaN"]
    fn pg_numeric_to_u64_saturating_rejects_nan() {
        let _ = super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::NaN);
    }

    #[test]
    #[should_panic = "SUM(non_negative_bigint) has zero fractional scale"]
    fn pg_numeric_to_u64_saturating_rejects_fractional_scale() {
        let _ = super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Positive {
            weight: 0,
            scale: 1,
            digits: vec![1],
        });
    }

    #[test]
    #[should_panic = "integer SUM(non_negative_bigint) has non-negative weight"]
    fn pg_numeric_to_u64_saturating_rejects_negative_weight() {
        let _ = super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Positive {
            weight: -1,
            scale: 0,
            digits: vec![1],
        });
    }

    #[test]
    #[should_panic = "integer SUM(non_negative_bigint) has no fractional groups"]
    fn pg_numeric_to_u64_saturating_rejects_fractional_groups() {
        let _ = super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Positive {
            weight: 0,
            scale: 0,
            digits: vec![1, 2],
        });
    }

    #[test]
    #[should_panic = "PgNumeric digit is base 10000"]
    fn pg_numeric_to_u64_saturating_rejects_out_of_range_digit() {
        let _ = super::pg_numeric_to_u64_saturating(diesel::pg::data_types::PgNumeric::Positive {
            weight: 0,
            scale: 0,
            digits: vec![10_000],
        });
    }
}
