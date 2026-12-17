pub enum Scope {
    Project(database::types::ProjectId),
    Run(database::types::RunId),
}

pub async fn list_jobs(
    pool: &database::Pool,
    scope: Scope,
) -> Result<Vec<database::queries::runs::JobRow>, database::Error> {
    pool.read(async move |connection| match scope {
        Scope::Project(id) => database::queries::runs::latest_mutation_jobs(connection, id).await,
        Scope::Run(id) => {
            let mut jobs = database::queries::runs::list_jobs_for_run(connection, id).await?;
            jobs.retain(|job| {
                job.kind == database::types::JobKind::Mutation && job.state.is_terminal()
            });
            Ok(jobs)
        },
    })
    .await
}

pub struct Report {
    pub current: artifacts::mutants::MutationReport,
    pub total: Option<u64>,
    pub comparison: Option<Comparison>,
}

pub struct Comparison {
    pub run_id: database::types::RunId,
    pub newly_missed: std::collections::BTreeSet<artifacts::mutants::MutantKey>,
}

pub(crate) async fn load_report(
    connection: &mut database::ReadConnection<'_>,
    job: &database::queries::runs::JobRow,
) -> Result<Option<artifacts::mutants::MutationReport>, database::Error> {
    let Some(path) = job.summary_json["report_path"].as_str() else {
        return Ok(None);
    };
    let Ok(path) = path.parse::<database::types::ArtifactRelativePath>() else {
        tracing::warn!(job_id = *job.id, "invalid mutation report path");
        return Ok(None);
    };
    let Some(bytes) =
        database::queries::runs::mutation_report_payload(connection, job.id, &path).await?
    else {
        return Ok(None);
    };
    let report = match serde_json::from_slice::<artifacts::mutants::MutationReport>(&bytes) {
        Ok(report) => report,
        Err(error) => {
            tracing::warn!(job_id = *job.id, %error, "invalid mutation report");
            return Ok(None);
        },
    };
    let tested = report.total();
    if tested > u64::try_from(artifacts::mutants::OUTCOMES_MAX).unwrap_or_else(|_| unreachable!())
        || job.summary_json["tested"].as_u64() != Some(tested)
        || job.summary_json["total"].as_u64().is_some_and(|total| tested > total)
    {
        tracing::warn!(job_id = *job.id, "inconsistent mutation counts");
        return Ok(None);
    }
    Ok(Some(report))
}

#[must_use]
pub enum GetReportOutcome {
    Found(Report),
    Unavailable,
}

pub async fn get_report(
    pool: &database::Pool,
    job_id: database::types::JobId,
) -> Result<GetReportOutcome, database::Error> {
    pool.read(async move |connection| {
        let Some(job) = database::queries::fuzz::get_job_by_id(connection, job_id).await? else {
            return Ok(GetReportOutcome::Unavailable);
        };
        if job.kind != database::types::JobKind::Mutation || !job.state.is_terminal() {
            return Ok(GetReportOutcome::Unavailable);
        }
        let Some(current) = load_report(connection, &job).await? else {
            return Ok(GetReportOutcome::Unavailable);
        };
        let Some(run) = database::queries::fuzz::get_run_by_id(connection, job.run_id).await?
        else {
            return Ok(GetReportOutcome::Unavailable);
        };
        let total = job.summary_json["total"].as_u64();
        let comparison = if let Some(previous) =
            database::queries::runs::previous_mutation_job(connection, run.project_id, &job).await?
            && let Some(report) = load_report(connection, &previous).await?
        {
            let keys: std::collections::BTreeSet<_> = report
                .missed_mutants
                .iter()
                .map(artifacts::mutants::SurvivingMutant::key)
                .collect();
            let newly_missed = current
                .missed_mutants
                .iter()
                .map(artifacts::mutants::SurvivingMutant::key)
                .filter(|key| !keys.contains(key))
                .collect();
            Some(Comparison { run_id: previous.run_id, newly_missed })
        } else {
            None
        };
        Ok(GetReportOutcome::Found(Report { current, total, comparison }))
    })
    .await
}
