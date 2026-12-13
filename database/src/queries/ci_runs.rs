use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;
use std::io::Write as _;

pub const LIST_LIMIT_MAX: u16 = 200;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::CiJobType)]
pub enum JobType {
    NixBuild,
    CargoTest,
    Fuzz,
    Mutants,
}

impl JobType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NixBuild => "nix_build",
            Self::CargoTest => "cargo_test",
            Self::Fuzz => "fuzz",
            Self::Mutants => "mutants",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "nix_build" => Some(Self::NixBuild),
            "cargo_test" => Some(Self::CargoTest),
            "fuzz" => Some(Self::Fuzz),
            "mutants" => Some(Self::Mutants),
            _ => None,
        }
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::CiJobType, diesel::pg::Pg> for JobType {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        out.write_all(self.as_str().as_bytes())?;
        Ok(diesel::serialize::IsNull::No)
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::CiJobType, diesel::pg::Pg> for JobType {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text = std::str::from_utf8(bytes.as_bytes())?;
        Self::parse(text).ok_or_else(|| format!("unknown ci_job_type: {text}").into())
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::CiRunStatus)]
pub enum RunStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
}

impl RunStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::CiRunStatus, diesel::pg::Pg> for RunStatus {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        out.write_all(self.as_str().as_bytes())?;
        Ok(diesel::serialize::IsNull::No)
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::CiRunStatus, diesel::pg::Pg>
    for RunStatus
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text = std::str::from_utf8(bytes.as_bytes())?;
        Self::parse(text).ok_or_else(|| format!("unknown ci_run_status: {text}").into())
    }
}

#[derive(Debug, Clone, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::ci_runs, check_for_backend(diesel::pg::Pg))]
pub struct RunRow {
    pub id: crate::types::CiRunId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::CiProjectId,
    pub machine_id: Option<crate::types::CiMachineId>,
    pub git_ref: String,
    pub job_type: JobType,
    pub target_nix_system: String,
    pub status: RunStatus,
    pub exit_code: Option<i32>,
    pub log_tail: String,
    pub created_at: time::OffsetDateTime,
    pub started_at: Option<time::OffsetDateTime>,
    pub finished_at: Option<time::OffsetDateTime>,
}

pub async fn create(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::CiProjectId,
    git_ref: &str,
    job_type: JobType,
    target_nix_system: &str,
) -> Result<RunRow, crate::Error> {
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    diesel::insert_into(crate::schema::ci_runs::table)
        .values((
            crate::schema::ci_runs::public_id.eq(public_id),
            crate::schema::ci_runs::project_id.eq(project_id),
            crate::schema::ci_runs::git_ref.eq(git_ref),
            crate::schema::ci_runs::job_type.eq(job_type),
            crate::schema::ci_runs::target_nix_system.eq(target_nix_system),
            crate::schema::ci_runs::status.eq(RunStatus::Queued),
            crate::schema::ci_runs::log_tail.eq(""),
            crate::schema::ci_runs::created_at.eq(now),
        ))
        .returning(RunRow::as_select())
        .get_one(connection)
        .await
}

pub async fn claim_next_for_system(
    connection: &mut crate::WriteConnection<'_>,
    machine_id: crate::types::CiMachineId,
    nix_system: &str,
) -> Result<Option<RunRow>, crate::Error> {
    let Some(candidate) = crate::schema::ci_runs::table
        .filter(crate::schema::ci_runs::status.eq(RunStatus::Queued))
        .filter(crate::schema::ci_runs::target_nix_system.eq(nix_system))
        .order_by((crate::schema::ci_runs::created_at.asc(), crate::schema::ci_runs::id.asc()))
        .select(RunRow::as_select())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    let now = connection.now();
    let claimed = diesel::update(
        crate::schema::ci_runs::table
            .find(candidate.id)
            .filter(crate::schema::ci_runs::status.eq(RunStatus::Queued)),
    )
    .set((
        crate::schema::ci_runs::machine_id.eq(Some(machine_id)),
        crate::schema::ci_runs::status.eq(RunStatus::Running),
        crate::schema::ci_runs::started_at.eq(Some(now)),
    ))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await?;
    Ok(Some(claimed))
}

pub async fn find_by_public_id(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<RunRow>, crate::Error> {
    crate::schema::ci_runs::table
        .filter(crate::schema::ci_runs::public_id.eq(public_id))
        .select(RunRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn update_outcome(
    connection: &mut crate::WriteConnection<'_>,
    run_id: crate::types::CiRunId,
    machine_id: crate::types::CiMachineId,
    status: RunStatus,
    exit_code: Option<i32>,
    log_tail: &str,
) -> Result<RunRow, crate::Error> {
    let now = connection.now();
    let finished_at = match status {
        RunStatus::Succeeded | RunStatus::Failed => Some(now.get()),
        RunStatus::Queued | RunStatus::Running => None,
    };
    diesel::update(
        crate::schema::ci_runs::table
            .find(run_id)
            .filter(crate::schema::ci_runs::machine_id.eq(Some(machine_id))),
    )
    .set((
        crate::schema::ci_runs::status.eq(status),
        crate::schema::ci_runs::exit_code.eq(exit_code),
        crate::schema::ci_runs::log_tail.eq(log_tail),
        crate::schema::ci_runs::finished_at.eq(finished_at),
    ))
    .returning(RunRow::as_select())
    .get_one(connection)
    .await
}

pub async fn list_recent(
    connection: &mut crate::ReadConnection<'_>,
    limit: u16,
) -> Result<Vec<RunRow>, crate::Error> {
    let limit = std::num::NonZeroU16::new(limit.min(LIST_LIMIT_MAX))
        .unwrap_or(std::num::NonZeroU16::MIN);
    crate::schema::ci_runs::table
        .order_by((crate::schema::ci_runs::created_at.desc(), crate::schema::ci_runs::id.desc()))
        .select(RunRow::as_select())
        .load_up_to(connection, limit)
        .await
}
